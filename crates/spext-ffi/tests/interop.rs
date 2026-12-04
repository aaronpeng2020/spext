//! iOS 的历史库（`HistoryStore` 建的表）和桌面端的历史库（Handy 的迁移建的表 + SPEXT 的附属表）
//! 经参考服务端同步：两边的条目、词库、改后文本、删除都互通。两边都走同一个 `SyncClient`（同一个引擎），
//! 不同的只是库是谁建的——这正是 iOS 方案要证明的（docs/m6.md「历史」）。

mod common;

use rusqlite::{params, Connection};
use spext_ffi::history::{HistoryAsr, HistoryMode, HistoryStore, NewHistoryEntry};
use spext_ffi::lexicon::Lexicon;
use spext_ffi::sync::{generate_sync_key, SyncAccount, SyncClient};
use std::path::Path;
use std::sync::Arc;

/// 照 Handy 的迁移顺序建桌面端的 history.db（`src-tauri/src/managers/history.rs`），再加 SPEXT 的附属表。
fn desktop_history(path: &Path) -> Connection {
    let c = Connection::open(path).unwrap();
    c.execute_batch(
        "CREATE TABLE IF NOT EXISTS transcription_history (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            file_name TEXT NOT NULL,
            timestamp INTEGER NOT NULL,
            saved BOOLEAN NOT NULL DEFAULT 0,
            title TEXT NOT NULL,
            transcription_text TEXT NOT NULL
        );
        ALTER TABLE transcription_history ADD COLUMN post_processed_text TEXT;
        ALTER TABLE transcription_history ADD COLUMN post_process_prompt TEXT;
        ALTER TABLE transcription_history ADD COLUMN post_process_requested BOOLEAN NOT NULL DEFAULT 0;
        ALTER TABLE transcription_history ADD COLUMN source_name TEXT;
        ALTER TABLE transcription_history ADD COLUMN language TEXT;
        ALTER TABLE transcription_history ADD COLUMN language_source TEXT;
        CREATE TABLE IF NOT EXISTS spext_entry_modes (
            file_name TEXT PRIMARY KEY, mode_id TEXT NOT NULL, mode_name TEXT NOT NULL);
        CREATE TABLE IF NOT EXISTS spext_entry_corrections (
            file_name TEXT PRIMARY KEY, status TEXT NOT NULL, reason TEXT, latency_ms INTEGER);
        CREATE TABLE IF NOT EXISTS spext_entry_edits (
            file_name TEXT PRIMARY KEY, id TEXT NOT NULL, edited_text TEXT NOT NULL, source TEXT NOT NULL,
            created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL, deleted INTEGER NOT NULL DEFAULT 0);",
    )
    .unwrap();
    c
}

fn account(server: &str, key: &str, name: &str, platform: &str) -> SyncAccount {
    SyncAccount {
        server: server.into(),
        key_code: key.into(),
        invite: None,
        device_name: name.into(),
        platform: platform.into(),
    }
}

fn s(p: &Path) -> String {
    p.to_string_lossy().into()
}

#[test]
fn ios_and_desktop_databases_sync_both_ways() {
    let server = common::Server::start();
    let key = generate_sync_key();

    // ---- 桌面端：Handy 写一条历史，SPEXT 记模式和校正状态；词库加一个词 ----
    let desk = tempfile::tempdir().unwrap();
    let dh = desk.path().join("history.db");
    let dl = desk.path().join("spext.db");
    let dconn = desktop_history(&dh);
    dconn
        .execute(
            "INSERT INTO transcription_history (file_name, timestamp, saved, title, transcription_text,
                post_processed_text, post_process_requested) VALUES (?1, ?2, 0, 'Dec 4', ?3, ?4, 1)",
            params!["handy-1764800000.wav", 1_764_800_000i64, "我们用卡夫卡做消息队列", "我们用 Kafka 做消息队列。"],
        )
        .unwrap();
    dconn
        .execute(
            "INSERT INTO spext_entry_modes (file_name, mode_id, mode_name) VALUES (?1, 'correct', '听写并校正')",
            params!["handy-1764800000.wav"],
        )
        .unwrap();
    dconn
        .execute(
            "INSERT INTO spext_entry_corrections (file_name, status, reason, latency_ms) VALUES (?1, 'corrected', NULL, 512)",
            params!["handy-1764800000.wav"],
        )
        .unwrap();
    let desk_lex = spext_core::lexicon::Store::open(&dl).unwrap();
    desk_lex
        .add_term("Kafka", spext_core::lexicon::Source::Manual)
        .unwrap();
    let desk_sync = SyncClient::open(
        Some(s(&dh)),
        Some(s(&dl)),
        s(&desk.path().join("sync.db")),
        Arc::new(common::UreqTransport::default()),
        None,
        false,
    )
    .unwrap();
    desk_sync
        .join(account(&server.url, &key, "Mac", "macos"), true)
        .unwrap();
    let r = desk_sync.sync().unwrap();
    assert!(r.pushed >= 2, "{r:?}");

    // ---- iOS：自己的库里有一条键盘听写和一个改正对；加入同一个空间 ----
    let ios = tempfile::tempdir().unwrap();
    let ih = ios.path().join("history.db");
    let il = ios.path().join("spext.db");
    let history = HistoryStore::open(s(&ih)).unwrap();
    let lexicon = Lexicon::open(s(&il)).unwrap();
    let mine = history
        .add(NewHistoryEntry {
            timestamp: 1_764_800_100,
            title: String::new(),
            transcription_text: "这个会画太长了".into(),
            post_processed_text: Some("这个会话太长了。".into()),
            post_process_prompt: None,
            post_process_requested: true,
            source_name: Some("com.apple.MobileSMS".into()),
            language: Some("zh".into()),
            language_source: None,
            mode: Some(HistoryMode {
                id: "correct".into(),
                name: "听写并校正".into(),
            }),
            correction: None,
            asr: Some(HistoryAsr {
                engine: "local".into(),
                provider: None,
                model: Some("sensevoice-small".into()),
                error: None,
                latency_ms: Some(64),
            }),
            translation: None,
        })
        .unwrap();
    lexicon
        .add_pair("会画".into(), "会话".into(), true)
        .unwrap();
    let ios_sync = SyncClient::open(
        Some(s(&ih)),
        Some(s(&il)),
        s(&ios.path().join("sync.db")),
        Arc::new(common::UreqTransport::default()),
        None,
        false,
    )
    .unwrap();
    let preview = ios_sync
        .preview_join(account(&server.url, &key, "iPhone", "ios"))
        .unwrap();
    assert_eq!(preview.host, "127.0.0.1");
    assert!(!preview.secure);
    assert!(preview.local_records >= 2, "{preview:?}");
    ios_sync
        .join(account(&server.url, &key, "iPhone", "ios"), true)
        .unwrap();
    let r = ios_sync.sync().unwrap();
    assert!(r.applied >= 2 && r.pushed >= 2, "{r:?}");
    assert!(r.changed.iter().any(|c| c == "entry"), "{r:?}");
    desk_sync.sync().unwrap();

    // iOS 看到桌面端的条目（带模式、校正状态）和词
    let all = history.list(0, 10, None).unwrap();
    assert_eq!(all.len(), 2);
    let from_desk = all
        .iter()
        .find(|e| e.file_name == "handy-1764800000.wav")
        .expect("desktop entry on iOS");
    assert_eq!(from_desk.final_text, "我们用 Kafka 做消息队列。");
    assert_eq!(from_desk.mode.as_ref().unwrap().id, "correct");
    assert_eq!(from_desk.correction.as_ref().unwrap().latency_ms, Some(512));
    assert!(lexicon
        .list_terms()
        .unwrap()
        .iter()
        .any(|t| t.term == "Kafka"));

    // 桌面端看到 iOS 的条目（带识别引擎）和改正对
    let (text, model): (String, String) = dconn
        .query_row(
            "SELECT h.post_processed_text, a.model FROM transcription_history h
             JOIN spext_entry_asr a ON a.file_name = h.file_name WHERE h.file_name = ?1",
            params![mine.file_name],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(text, "这个会话太长了。");
    assert_eq!(model, "sensevoice-small");
    assert!(desk_lex
        .list_pairs()
        .unwrap()
        .iter()
        .any(|p| p.wrong == "会画" && p.right == "会话" && p.confirmed));

    // iOS 改了桌面端那条的字 → 桌面端看到改后文本
    history
        .set_edited(
            "handy-1764800000.wav".into(),
            "我们用 Kafka 做消息队列！".into(),
            "history".into(),
        )
        .unwrap();
    ios_sync.sync().unwrap();
    desk_sync.sync().unwrap();
    let edited: String = dconn
        .query_row(
            "SELECT edited_text FROM spext_entry_edits WHERE file_name = 'handy-1764800000.wav' AND deleted = 0",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(edited, "我们用 Kafka 做消息队列！");

    // iOS 删除自己那条 → 桌面端也删；保留期清理（本机忘掉）不传播
    assert!(history.delete(mine.file_name.clone()).unwrap());
    assert_eq!(history.forget_older_than(i64::MAX).unwrap(), 1);
    ios_sync.sync().unwrap();
    desk_sync.sync().unwrap();
    let left: Vec<String> = dconn
        .prepare("SELECT file_name FROM transcription_history")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    assert_eq!(left, vec!["handy-1764800000.wav".to_string()]);

    // 设备列表、撤销、停止
    let devices = ios_sync.devices().unwrap();
    assert_eq!(devices.len(), 2);
    assert!(devices.iter().all(|d| d.verified));
    let mac = devices.iter().find(|d| !d.this_device).unwrap();
    assert_eq!(mac.platform, "macos");
    ios_sync.revoke(mac.id.clone()).unwrap();
    let err = desk_sync.sync().unwrap_err();
    assert!(
        matches!(err, spext_ffi::sync::SyncError::Revoked),
        "{err:?}"
    );
    let rot = ios_sync.rotate().unwrap();
    assert_ne!(rot.pairing.key_code, key);
    ios_sync.leave(true).unwrap();
    assert!(!ios_sync.status().unwrap().configured);
}

#[test]
fn a_server_that_is_down_is_a_transient_network_error() {
    let dir = tempfile::tempdir().unwrap();
    // 历史库要先由 HistoryStore 建好（同步只装触发器，不建表）
    HistoryStore::open(s(&dir.path().join("history.db"))).unwrap();
    let c = SyncClient::open(
        Some(s(&dir.path().join("history.db"))),
        None,
        s(&dir.path().join("sync.db")),
        Arc::new(common::UreqTransport::default()),
        None,
        false,
    )
    .unwrap();
    // 预览不联网；地址合规就能加入，第一次同步才连不上
    c.join(
        account("http://127.0.0.1:9", &generate_sync_key(), "x", "ios"),
        true,
    )
    .unwrap();
    let err = c.sync().unwrap_err();
    assert!(
        matches!(err, spext_ffi::sync::SyncError::Network { .. }),
        "{err:?}"
    );
    let err = c
        .preview_join(account(
            "http://example.com",
            &generate_sync_key(),
            "x",
            "ios",
        ))
        .unwrap_err();
    assert!(
        matches!(err, spext_ffi::sync::SyncError::BadServer { .. }),
        "{err:?}"
    );
}
