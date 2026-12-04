//! 「桌面端设备」一侧，配合 iOS 模拟器里的 `InteropTests` 跑（`ios/tools/run-interop.sh` 编排，docs/m6.md 工作包 4）。
//!
//! 桌面端的数据结构照桌面端来：history.db 按 Handy 的迁移 + SPEXT 的附属表建（不经 `HistoryStore`），
//! 词库用 spext-core 的 `Store`，模式和提示词是桌面端 `settings` 里的 JSON（带只属于这台设备的字段），
//! 经和桌面端 `sync/docs.rs` 同样规则的 `SyncDocStore` 进同步。删除走桌面端的路径（`hooks::entry_deleted` 再删行）。
//!
//! 分三段，每段是一次 `cargo test`，由环境变量选：
//! - `SPEXT_INTEROP_PHASE=desktop-setup`：写数据、开同步空间、写出配对链接；
//! - `desktop-verify`：同步，检查 iOS 那边的数据都到了，再删一条、加一条、改提示词；
//! - `desktop-final`：同步，确认 iOS 停止同步时清空了服务器。
//!
//! 没设这些变量时什么都不做（`cargo test` 照常过）。

mod common;

use rusqlite::{params, Connection};
use serde_json::{json, Map, Value};
use spext_ffi::sync::{
    make_pairing, DocStoreError, SyncAccount, SyncClient, SyncDoc, SyncDocStore,
};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

const D1: &str = "handy-1764800000.wav";
const D2: &str = "handy-1764800050.wav";
const D3: &str = "handy-1764800070.wav";
const D4: &str = "handy-1764800900.wav";

fn s(p: &Path) -> String {
    p.to_string_lossy().into()
}

/// 桌面端的 history.db：Handy 的迁移 + SPEXT 的附属表（`src-tauri/src/spext/history.rs`、`translate.rs`）。
fn desktop_history(path: &Path) -> Connection {
    let fresh = !path.exists();
    let c = Connection::open(path).unwrap();
    if fresh {
        c.execute_batch(
            "CREATE TABLE transcription_history (
                id INTEGER PRIMARY KEY AUTOINCREMENT, file_name TEXT NOT NULL, timestamp INTEGER NOT NULL,
                saved BOOLEAN NOT NULL DEFAULT 0, title TEXT NOT NULL, transcription_text TEXT NOT NULL);
            ALTER TABLE transcription_history ADD COLUMN post_processed_text TEXT;
            ALTER TABLE transcription_history ADD COLUMN post_process_prompt TEXT;
            ALTER TABLE transcription_history ADD COLUMN post_process_requested BOOLEAN NOT NULL DEFAULT 0;
            ALTER TABLE transcription_history ADD COLUMN source_name TEXT;
            ALTER TABLE transcription_history ADD COLUMN language TEXT;
            ALTER TABLE transcription_history ADD COLUMN language_source TEXT;
            CREATE TABLE spext_entry_modes (file_name TEXT PRIMARY KEY, mode_id TEXT NOT NULL, mode_name TEXT NOT NULL);
            CREATE TABLE spext_entry_corrections (file_name TEXT PRIMARY KEY, status TEXT NOT NULL, reason TEXT, latency_ms INTEGER);
            CREATE TABLE spext_entry_asr (file_name TEXT PRIMARY KEY, engine TEXT NOT NULL, provider TEXT, model TEXT,
                error TEXT, latency_ms INTEGER);
            CREATE TABLE spext_entry_translations (file_name TEXT PRIMARY KEY, target TEXT NOT NULL, source_lang TEXT,
                status TEXT NOT NULL, reason TEXT, latency_ms INTEGER, corrected INTEGER NOT NULL DEFAULT 0);
            CREATE TABLE spext_entry_edits (file_name TEXT PRIMARY KEY, id TEXT NOT NULL, edited_text TEXT NOT NULL,
                source TEXT NOT NULL, created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL,
                deleted INTEGER NOT NULL DEFAULT 0);",
        )
        .unwrap();
    }
    c
}

/// 桌面端设置里的模式和提示词（`spext_modes` / `spext_prompts` 的形状），存成一个 JSON 文件。
/// 规则照 `src-tauri/src/spext/sync/docs.rs`：模式只同步 name、post_process、prompt_id、target_language，
/// enabled、activation、model 是这台设备的；新来的模式打开、没有快捷键。
struct DesktopDocs {
    path: PathBuf,
    lock: Mutex<()>,
}

const MODE_FIELDS: [&str; 4] = ["name", "post_process", "prompt_id", "target_language"];

impl DesktopDocs {
    fn read(&self) -> Value {
        serde_json::from_str(&std::fs::read_to_string(&self.path).unwrap()).unwrap()
    }
    fn write(&self, v: &Value) {
        std::fs::write(&self.path, serde_json::to_string_pretty(v).unwrap()).unwrap();
    }
    fn array<'a>(v: &'a mut Value, coll: &str) -> &'a mut Vec<Value> {
        v[if coll == "mode" { "modes" } else { "prompts" }]
            .as_array_mut()
            .unwrap()
    }
}

impl SyncDocStore for DesktopDocs {
    fn collections(&self) -> Vec<String> {
        vec!["mode".into(), "prompt".into()]
    }

    fn list(&self, collection: String) -> Result<Vec<SyncDoc>, DocStoreError> {
        let mut v = self.read();
        Ok(Self::array(&mut v, &collection)
            .iter()
            .map(|item| {
                let mut doc = Map::new();
                if collection == "mode" {
                    for f in MODE_FIELDS {
                        doc.insert(f.into(), item[f].clone());
                    }
                    if let Some(extra) = item.get("sync_extras").and_then(|e| e.as_object()) {
                        for (k, val) in extra {
                            doc.insert(k.clone(), val.clone());
                        }
                    }
                } else {
                    doc.insert("name".into(), item["name"].clone());
                    doc.insert("prompt".into(), item["prompt"].clone());
                }
                SyncDoc {
                    key: item["id"].as_str().unwrap().into(),
                    json: Value::Object(doc).to_string(),
                }
            })
            .collect())
    }

    fn put(&self, collection: String, key: String, json: String) -> Result<(), DocStoreError> {
        let _g = self.lock.lock().unwrap();
        let doc: Map<String, Value> =
            serde_json::from_str(&json).map_err(|e| DocStoreError::Failed {
                message: e.to_string(),
            })?;
        let mut v = self.read();
        let items = Self::array(&mut v, &collection);
        let existing = items.iter_mut().find(|i| i["id"] == key.as_str());
        if collection == "mode" {
            let extras: Map<String, Value> = doc
                .iter()
                .filter(|(k, _)| !MODE_FIELDS.contains(&k.as_str()))
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect();
            match existing {
                Some(m) => {
                    for f in MODE_FIELDS {
                        m[f] = doc.get(f).cloned().unwrap_or(Value::Null);
                    }
                    m["sync_extras"] = Value::Object(extras);
                }
                None => items.push(json!({
                    "id": key, "name": doc["name"], "enabled": true, "activation": null, "model": null,
                    "post_process": doc.get("post_process").cloned().unwrap_or(json!(false)),
                    "prompt_id": doc.get("prompt_id").cloned().unwrap_or(Value::Null),
                    "target_language": doc.get("target_language").cloned().unwrap_or(Value::Null),
                    "updated_at": 0, "sync_extras": extras,
                })),
            }
        } else {
            match existing {
                Some(p) => {
                    p["name"] = doc["name"].clone();
                    p["prompt"] = doc["prompt"].clone();
                }
                None => {
                    items.push(json!({"id": key, "name": doc["name"], "prompt": doc["prompt"]}))
                }
            }
        }
        self.write(&v);
        Ok(())
    }

    fn remove(&self, collection: String, key: String) -> Result<(), DocStoreError> {
        let _g = self.lock.lock().unwrap();
        let mut v = self.read();
        let items = Self::array(&mut v, &collection);
        if collection == "mode" && items.len() <= 1 {
            return Ok(());
        }
        items.retain(|i| i["id"] != key.as_str());
        self.write(&v);
        Ok(())
    }
}

struct Desktop {
    dir: PathBuf,
    history: Connection,
    lexicon: spext_core::lexicon::Store,
    docs: Arc<DesktopDocs>,
    sync: Arc<SyncClient>,
}

fn desktop(dir: &Path) -> Desktop {
    std::fs::create_dir_all(dir).unwrap();
    let history = desktop_history(&dir.join("history.db"));
    let lexicon = spext_core::lexicon::Store::open(&dir.join("spext.db")).unwrap();
    let docs_path = dir.join("settings-modes.json");
    if !docs_path.exists() {
        std::fs::write(
            &docs_path,
            json!({
                "modes": [
                    {"id": "transcribe", "name": "听写", "enabled": true, "activation": "option+space", "model": "local",
                     "post_process": false, "prompt_id": null, "target_language": null, "updated_at": 1},
                    {"id": "mode_translate_en", "name": "说中文出英文", "enabled": true, "activation": "option+shift+t",
                     "model": null, "post_process": true, "prompt_id": null, "target_language": "en", "updated_at": 1},
                    {"id": "mode_desk_ja", "name": "翻译成日文", "enabled": true, "activation": "option+shift+j",
                     "model": "online:groq", "post_process": true, "prompt_id": null, "target_language": "ja", "updated_at": 1,
                     "sync_extras": {"future_field": {"from": "a newer desktop"}}}
                ],
                "prompts": [
                    {"id": "spext_correct_zh", "name": "中英混说校正（SPEXT）", "prompt": "桌面端的提示词"},
                    {"id": "p_desk", "name": "会议纪要", "prompt": "整理成会议纪要。"}
                ]
            })
            .to_string(),
        )
        .unwrap();
    }
    let docs = Arc::new(DesktopDocs {
        path: docs_path,
        lock: Mutex::new(()),
    });
    let sync = SyncClient::open(
        Some(s(&dir.join("history.db"))),
        Some(s(&dir.join("spext.db"))),
        s(&dir.join("sync.db")),
        Arc::new(common::UreqTransport::default()),
        Some(docs.clone()),
        false,
    )
    .unwrap();
    Desktop {
        dir: dir.into(),
        history,
        lexicon,
        docs,
        sync,
    }
}

fn account(url: &str, key: &str) -> SyncAccount {
    SyncAccount {
        server: url.into(),
        key_code: key.into(),
        invite: None,
        device_name: "Mac".into(),
        platform: "macos".into(),
    }
}

fn add_entry(c: &Connection, file: &str, ts: i64, text: &str, post: Option<&str>) {
    c.execute(
        "INSERT INTO transcription_history (file_name, timestamp, saved, title, transcription_text,
            post_processed_text, post_process_requested, language) VALUES (?1, ?2, 0, 'Dec 4', ?3, ?4, ?5, 'zh')",
        params![file, ts, text, post, post.is_some()],
    )
    .unwrap();
}

fn files(c: &Connection) -> Vec<String> {
    c.prepare("SELECT file_name FROM transcription_history ORDER BY timestamp")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
}

#[test]
fn desktop_device() {
    let (Ok(phase), Ok(dir), Ok(url)) = (
        std::env::var("SPEXT_INTEROP_PHASE"),
        std::env::var("SPEXT_INTEROP_DIR"),
        std::env::var("SPEXT_INTEROP_URL"),
    ) else {
        return;
    };
    let shared = PathBuf::from(dir);
    let d = desktop(&shared.join("desktop"));
    // 桌面端的密钥在系统钥匙串里；这里放在测试目录，重开时交给引擎（`set_account`）
    if let Ok(key) = std::fs::read_to_string(d.dir.join("key.txt")) {
        d.sync.set_account(account(&url, key.trim())).unwrap();
    }
    match phase.as_str() {
        "desktop-setup" => setup(&d, &shared, &url),
        "desktop-verify" => verify(&d, &shared),
        "desktop-final" => fin(&d),
        other => panic!("unknown phase {other}"),
    }
}

fn setup(d: &Desktop, shared: &Path, url: &str) {
    let c = &d.history;
    add_entry(
        c,
        D1,
        1_764_800_000,
        "我们用卡夫卡做消息队列",
        Some("我们用 Kafka 做消息队列。"),
    );
    c.execute(
        "INSERT INTO spext_entry_modes VALUES (?1, 'transcribe_with_post_process', '听写并校正')",
        params![D1],
    )
    .unwrap();
    c.execute(
        "INSERT INTO spext_entry_corrections VALUES (?1, 'corrected', NULL, 512)",
        params![D1],
    )
    .unwrap();
    // 桌面端改过 D1 的字
    c.execute(
        "INSERT INTO spext_entry_edits VALUES (?1, 'desk-edit-1', '我们用 Kafka 做消息队列，周五上线。', 'history', 1764800010000, 1764800010000, 0)",
        params![D1],
    )
    .unwrap();
    // 一条译文
    add_entry(
        c,
        D2,
        1_764_800_050,
        "明天上午十点开会",
        Some("The meeting is at 10 a.m. tomorrow."),
    );
    c.execute(
        "INSERT INTO spext_entry_modes VALUES (?1, 'mode_translate_en', '说中文出英文')",
        params![D2],
    )
    .unwrap();
    c.execute(
        "INSERT INTO spext_entry_translations VALUES (?1, 'en', 'zh', 'translated', NULL, 900, 0)",
        params![D2],
    )
    .unwrap();
    // iOS 会删掉的那条
    add_entry(c, D3, 1_764_800_070, "这条会在手机上删掉", None);

    d.lexicon
        .add_term("Kafka", spext_core::lexicon::Source::Manual)
        .unwrap();
    d.lexicon
        .add_pair(
            "卡夫卡",
            "Kafka",
            spext_core::lexicon::PairSource::Manual,
            true,
            0,
            None,
        )
        .unwrap();
    d.lexicon
        .add_accepted("as soon as possible", "com.apple.mail", 1_764_800_000_000)
        .unwrap();

    let key = spext_ffi::sync::generate_sync_key();
    std::fs::write(d.dir.join("key.txt"), &key).unwrap();
    d.sync.join(account(url, &key), true).unwrap();
    let r = d.sync.sync().unwrap();
    assert!(r.pushed >= 8, "{r:?}");
    let pairing = make_pairing(url.into(), key).unwrap();
    std::fs::write(shared.join("link.txt"), &pairing.link).unwrap();
    println!("desktop-setup: pushed {}", r.pushed);
}

fn verify(d: &Desktop, shared: &Path) {
    let r = d.sync.sync().unwrap();
    println!("desktop-verify: pulled {} applied {}", r.pulled, r.applied);
    let ids: Value =
        serde_json::from_str(&std::fs::read_to_string(shared.join("ios-ids.json")).unwrap())
            .unwrap();
    let c = &d.history;
    let all = files(c);
    // iOS 删掉的那条，桌面端也没了；iOS 自己的几条都到了
    assert!(!all.contains(&D3.to_string()), "{all:?}");
    assert!(all.contains(&D1.to_string()));
    for k in ["before_join", "translated", "learned", "rejected"] {
        let f = ids[k].as_str().unwrap();
        assert!(all.contains(&f.to_string()), "{k} {f} missing: {all:?}");
    }
    // iOS 的语音翻译：原文、译文、翻译状态
    let (orig, post, status, target): (String, String, String, String) = c
        .query_row(
            "SELECT h.transcription_text, h.post_processed_text, t.status, t.target FROM transcription_history h
             JOIN spext_entry_translations t ON t.file_name = h.file_name WHERE h.file_name = ?1",
            params![ids["translated"].as_str().unwrap()],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .unwrap();
    assert_eq!(orig, "我们明天开会");
    assert_eq!(post, "We'll meet tomorrow.");
    assert_eq!((status.as_str(), target.as_str()), ("translated", "en"));
    // iOS 改过的字（历史页的编辑）、改了桌面端那条译文
    let edited: String = c
        .query_row(
            "SELECT edited_text FROM spext_entry_edits WHERE file_name = ?1 AND deleted = 0",
            params![ids["learned"].as_str().unwrap()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(edited, ids["learned_text"].as_str().unwrap());
    let d2_edit: String = c
        .query_row(
            "SELECT edited_text FROM spext_entry_edits WHERE file_name = ?1 AND deleted = 0",
            params![D2],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(d2_edit, "The meeting is at 10:30 a.m. tomorrow.");

    // 学到的改正对、被否定的次数、接受的联想
    let wrong = ids["pair_wrong"].as_str().unwrap();
    let right = ids["pair_right"].as_str().unwrap();
    let pairs = d.lexicon.list_pairs().unwrap();
    let p = pairs
        .iter()
        .find(|p| p.wrong == wrong && p.right == right)
        .unwrap_or_else(|| panic!("pair {wrong}→{right} not on the desktop: {pairs:?}"));
    assert!(p.count >= 1, "{p:?}");
    assert_eq!(p.rejected, 1, "{p:?}");
    assert!(d.lexicon.count_accepted().unwrap() >= 2);
    let accepted: Vec<String> = d
        .lexicon
        .accepted_since(0)
        .unwrap()
        .into_iter()
        .map(|(_, t)| t)
        .collect();
    assert!(
        accepted.iter().any(|t| t == "see you tomorrow"),
        "{accepted:?}"
    );

    // 模式：iOS 改了名字、在手机上关掉了（不同步）；桌面端的快捷键、识别路线、新字段都还在；iOS 新建的翻译模式到了
    let v = d.docs.read();
    let modes = v["modes"].as_array().unwrap();
    let ja = modes.iter().find(|m| m["id"] == "mode_desk_ja").unwrap();
    assert_eq!(ja["name"], "日文");
    assert_eq!(ja["enabled"], true, "enabled belongs to each device");
    assert_eq!(ja["activation"], "option+shift+j");
    assert_eq!(ja["model"], "online:groq");
    assert_eq!(ja["target_language"], "ja");
    assert_eq!(ja["sync_extras"]["future_field"]["from"], "a newer desktop");
    let fr = modes
        .iter()
        .find(|m| m["id"] == ids["new_mode"].as_str().unwrap())
        .expect("the iPhone's new mode");
    assert_eq!(fr["target_language"], "fr");
    assert_eq!(fr["activation"], Value::Null);
    let p_ios = v["prompts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == "p_desk")
        .unwrap();
    assert_eq!(p_ios["prompt"], "整理成会议纪要。");

    // 桌面端这边：删一条（照桌面端的删除路径）、加一条、改一个提示词
    spext_sync::hooks::entry_deleted(c, D1).unwrap();
    c.execute(
        "DELETE FROM transcription_history WHERE file_name = ?1",
        params![D1],
    )
    .unwrap();
    add_entry(c, D4, 1_764_800_900, "桌面端后来的一条", None);
    let mut v = d.docs.read();
    for p in v["prompts"].as_array_mut().unwrap() {
        if p["id"] == "p_desk" {
            p["prompt"] = json!("整理成会议纪要，列出待办。");
        }
    }
    d.docs.write(&v);
    let r = d.sync.sync().unwrap();
    assert!(r.pushed >= 2, "{r:?}");
    println!("desktop-verify: ok, pushed {}", r.pushed);
}

fn fin(d: &Desktop) {
    // iOS 停止同步时清空了服务器：桌面端看到空间关了
    let err = d.sync.sync().unwrap_err();
    assert!(
        matches!(err, spext_ffi::sync::SyncError::SpaceClosed),
        "{err:?}"
    );
    println!("desktop-final: space closed as expected");
}
