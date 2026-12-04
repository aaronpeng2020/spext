//! 端到端：起真的参考服务端进程（127.0.0.1 随机端口），三台模拟设备各用一份真实的 SQLite 库，
//! 走完整的 HTTP + 加密流程：配对、全量、增量、冲突、删除、模式、撤销设备、从备份恢复、换密钥。

mod common;

use common::{add_entry, snapshot, DeviceFiles, ServerProcess};
use serde_json::json;
use spext_core::lexicon::{PairSource, Source};
use spext_sync::docs::SharedDocs;
use spext_sync::hlc::SystemClock;
use spext_sync::transport::UreqClient;
use spext_sync::{Account, Engine, Pairing, SyncError, SyncKey};
use std::sync::Arc;
use std::time::Duration;

struct Device {
    files: DeviceFiles,
    docs: SharedDocs,
    engine: Engine,
}

impl Device {
    fn new() -> Self {
        let files = DeviceFiles::new();
        let docs = SharedDocs::default();
        let engine = open_engine(&files, &docs);
        Device {
            files,
            docs,
            engine,
        }
    }

    fn join(&mut self, link: &str, name: &str) {
        let p = Pairing::parse(link, None).unwrap();
        self.engine
            .set_account(Account {
                server: p.server,
                key: p.key,
                invite: None,
                device_name: name.into(),
                platform: "test".into(),
            })
            .unwrap();
    }

    fn sync(&mut self) -> spext_sync::SyncReport {
        self.engine.sync().unwrap()
    }
}

fn open_engine(files: &DeviceFiles, docs: &SharedDocs) -> Engine {
    Engine::open(
        &files.paths(),
        Arc::new(UreqClient::new(Duration::from_secs(30))),
        Arc::new(SystemClock),
        Some(Box::new(docs.clone())),
    )
    .unwrap()
}

#[test]
fn three_devices_over_http() {
    let sdir = tempfile::tempdir().unwrap();
    let mut server = ServerProcess::start(&sdir.path().join("server.db"), &[]);

    // ---- A 有一些已有数据，开同步（生成密钥） ----
    let mut a = Device::new();
    {
        let s = a.files.store();
        let id = s.add_term("SPEXT", Source::Manual).unwrap().unwrap();
        s.bump_usage(&[id], 1).unwrap();
        s.add_pair(
            "绘画",
            "会话",
            PairSource::Manual,
            true,
            2,
            Some("开个绘画"),
        )
        .unwrap();
        s.add_accepted("明天见", "Notes", 1).unwrap();
        let h = a.files.history();
        for i in 0..20 {
            add_entry(
                &h,
                &format!("handy-{}.wav", 1000 + i),
                1000 + i,
                &format!("A 的第 {i} 句"),
            );
        }
        a.docs.0.lock().unwrap().items.insert(
            ("mode".into(), "translate-en".into()),
            json!({"name": "说中文出英文", "target_language": "en"}),
        );
    }
    let key = SyncKey::generate();
    let link = Pairing {
        server: server.url.clone(),
        key: key.clone(),
    }
    .to_link();
    a.join(&link, "A 的 Mac");
    let r = a.sync();
    // 词条 2（SPEXT、会话）+ 使用 1 + 改正对 1 + 次数 1 + 样例 1 + 联想 1 + 历史 20 + 模式 1
    assert_eq!(r.pushed, 28, "{r:?}");
    assert!(r.bytes_up > 0 && r.rejected == 0);

    // ---- B 扫码加入：全量 ----
    let mut b = Device::new();
    b.files
        .store()
        .add_term("自己的词", Source::Manual)
        .unwrap();
    b.join(&link, "B 的 PC");
    let rb = b.sync();
    assert_eq!(rb.applied, 28, "{rb:?}");
    assert!(rb.changed.contains("entry") && rb.changed.contains("term"));
    a.sync();
    assert_eq!(snapshot(&a.files), snapshot(&b.files));
    assert_eq!(snapshot(&a.files).terms.len(), 3);
    assert!(b
        .docs
        .0
        .lock()
        .unwrap()
        .items
        .contains_key(&("mode".into(), "translate-en".into())));

    // ---- 增量：一条 ----
    add_entry(&b.files.history(), "handy-5000.wav", 5000, "B 说的一句");
    let inc = b.sync();
    assert_eq!(inc.pushed, 1);
    let inc_a = a.sync();
    assert_eq!(inc_a.applied, 1);
    assert_eq!(snapshot(&a.files), snapshot(&b.files));

    // ---- 冲突：两边离线同时改同一个改正对，后改的赢；计数按设备求和 ----
    {
        let sa = a.files.store();
        let sb = b.files.store();
        let pa = sa.pair_state("绘画", "会话").unwrap().unwrap().id;
        let pb = sb.pair_state("绘画", "会话").unwrap().unwrap().id;
        sa.set_pair_disabled(&pa, true).unwrap();
        sa.bump_pair(&pa, 3, 0).unwrap();
        std::thread::sleep(Duration::from_millis(5));
        sb.set_pair_disabled(&pb, false).unwrap();
        sb.update_pair(&pb, "绘画", "会话", false).unwrap();
        sb.bump_pair(&pb, 1, 2).unwrap();
    }
    a.sync();
    b.sync();
    a.sync();
    let sa = snapshot(&a.files);
    assert_eq!(sa, snapshot(&b.files));
    let p = &sa.pairs[0];
    assert_eq!((p.2, p.3), (false, false), "B 后改：未确认、未禁用");
    assert_eq!((p.4, p.5), (2 + 3 + 1, 2), "次数 A 2+3、B 1；否定 B 2");

    // ---- 删除：用户在 A 上删一条历史，B 删掉并报告录音文件 ----
    {
        let h = a.files.history();
        spext_sync::hooks::entry_deleted(&h, "handy-1000.wav").unwrap();
        h.execute(
            "DELETE FROM transcription_history WHERE file_name = 'handy-1000.wav'",
            [],
        )
        .unwrap();
    }
    a.sync();
    let rd = b.sync();
    assert_eq!(rd.removed_files, vec!["handy-1000.wav".to_string()]);
    assert_eq!(snapshot(&a.files), snapshot(&b.files));

    // ---- 模式：B 改名、A 删除另一个 ----
    b.docs.0.lock().unwrap().items.insert(
        ("mode".into(), "translate-en".into()),
        json!({"name": "中译英", "target_language": "en"}),
    );
    b.sync();
    a.sync();
    assert_eq!(
        a.docs.0.lock().unwrap().items[&("mode".to_string(), "translate-en".to_string())]["name"],
        "中译英"
    );

    // ---- C 加入，之后被 A 撤销 ----
    let mut c = Device::new();
    c.join(&link, "C 的旧电脑");
    c.sync();
    assert_eq!(snapshot(&c.files), snapshot(&a.files));
    let devices = a.engine.devices().unwrap();
    assert_eq!(devices.len(), 3);
    assert!(devices
        .iter()
        .any(|d| d.name == "C 的旧电脑" && !d.this_device));
    assert!(devices
        .iter()
        .any(|d| d.name == "A 的 Mac" && d.this_device));
    let cid = devices
        .iter()
        .find(|d| d.name == "C 的旧电脑")
        .unwrap()
        .id
        .clone();
    a.engine.revoke(&cid).unwrap();
    assert_eq!(c.engine.sync().unwrap_err(), SyncError::Revoked);

    // ---- 从备份恢复：B 的库先备份，之后 A 删了一个词；B 换回备份重新加入，词不会复活 ----
    let backup = tempfile::tempdir().unwrap();
    for f in ["spext.db", "history.db", "sync.db"] {
        // WAL 先落盘
        let conn = rusqlite::Connection::open(b.files.dir.path().join(f)).unwrap();
        conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")
            .unwrap();
        std::fs::copy(b.files.dir.path().join(f), backup.path().join(f)).unwrap();
    }
    {
        let s = a.files.store();
        let id = s.term_id("自己的词").unwrap().unwrap();
        s.delete_term(&id).unwrap();
    }
    a.sync();
    b.sync();
    assert!(!snapshot(&b.files).terms.iter().any(|t| t.0 == "自己的词"));
    drop(std::mem::replace(
        &mut b.engine,
        open_engine(&c.files, &c.docs),
    ));
    for f in ["spext.db", "history.db", "sync.db"] {
        for suffix in ["-wal", "-shm"] {
            let _ = std::fs::remove_file(b.files.dir.path().join(format!("{f}{suffix}")));
        }
        std::fs::copy(backup.path().join(f), b.files.dir.path().join(f)).unwrap();
    }
    b.engine = open_engine(&b.files, &b.docs);
    b.join(&link, "B 的 PC");
    assert!(
        snapshot(&b.files).terms.iter().any(|t| t.0 == "自己的词"),
        "备份里还有"
    );
    b.sync();
    a.sync();
    assert!(
        !snapshot(&b.files).terms.iter().any(|t| t.0 == "自己的词"),
        "恢复后被删除标记压下去"
    );
    assert!(
        !snapshot(&a.files).terms.iter().any(|t| t.0 == "自己的词"),
        "没有复活"
    );
    assert_eq!(snapshot(&a.files), snapshot(&b.files));

    // ---- 换密钥：A 生成新密钥，旧空间关闭；B 用新链接重新加入 ----
    let rotation = a.engine.rotate().unwrap();
    assert!(
        rotation.error.is_none() && rotation.old_space_closed,
        "{rotation:?}"
    );
    let new_pairing = rotation.pairing;
    assert_ne!(new_pairing.key, key);
    assert_eq!(b.engine.sync().unwrap_err(), SyncError::SpaceClosed);
    assert_eq!(c.engine.sync().unwrap_err(), SyncError::SpaceClosed);
    b.join(&new_pairing.to_link(), "B 的 PC");
    b.files
        .store()
        .add_term("换钥匙后加的", Source::Manual)
        .unwrap();
    b.sync();
    a.sync();
    let sa = snapshot(&a.files);
    assert_eq!(sa, snapshot(&b.files));
    assert!(sa.terms.iter().any(|t| t.0 == "换钥匙后加的"));
    assert!(
        !sa.entries.iter().any(|e| e.0 == "A 的第 0 句"),
        "删掉的历史没有复活"
    );
    assert_eq!(a.engine.devices().unwrap().len(), 2);

    // ---- 退出并清空服务端 ----
    a.engine.leave(true).unwrap();
    assert_eq!(b.engine.sync().unwrap_err(), SyncError::SpaceClosed);
    assert_eq!(a.engine.sync().unwrap_err(), SyncError::NotConfigured);

    server.stop();
}

#[test]
fn a_wrong_key_or_server_down_reports_clearly() {
    let sdir = tempfile::tempdir().unwrap();
    let mut server = ServerProcess::start(&sdir.path().join("server.db"), &["--invite", "letmein"]);
    let mut a = Device::new();
    let key = SyncKey::generate();
    a.join(
        &Pairing {
            server: server.url.clone(),
            key,
        }
        .to_link(),
        "A",
    );
    assert_eq!(a.engine.sync().unwrap_err(), SyncError::InviteRequired);
    let url = server.url.clone();
    server.stop();
    let err = a.engine.sync().unwrap_err();
    assert!(err.is_transient(), "{err:?}");
    assert!(matches!(err, SyncError::Api(_)));
    let _ = url;
}
