//! 服务端不可信：直接改服务端的库，模拟被攻破的服务端篡改、调包、回放旧版本。
//! 客户端要拒收篡改和调包的记录（不应用、不中断同步），回放的旧版本不能把本机已有的新版本盖掉。

mod common;

use common::{snapshot, DeviceFiles, InProc};
use spext_core::lexicon::Source;
use spext_sync::hlc::SystemClock;
use spext_sync::{Account, Engine, SyncKey};
use spext_sync_server::service::{Config, Service};
use spext_sync_server::store::Store;
use std::sync::Arc;

fn device(net: &Arc<InProc>, key: &SyncKey, name: &str) -> (DeviceFiles, Engine) {
    let files = DeviceFiles::new();
    let mut e = Engine::open(&files.paths(), net.clone(), Arc::new(SystemClock), None).unwrap();
    e.set_account(Account {
        server: "http://inproc".into(),
        key: key.clone(),
        invite: None,
        device_name: name.into(),
        platform: "test".into(),
    })
    .unwrap();
    (files, e)
}

fn terms(files: &DeviceFiles) -> Vec<String> {
    snapshot(files).terms.into_iter().map(|t| t.0).collect()
}

#[test]
fn tampered_swapped_and_replayed_records_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("server.db");
    let svc = Arc::new(Service::new(
        Store::open(&db).unwrap(),
        Config::default(),
        spext_sync_server::service::system_clock(),
    ));
    let net = Arc::new(InProc::new(svc));
    let key = SyncKey::generate();
    let (a_files, mut a) = device(&net, &key, "A");
    for t in ["甲", "乙", "丙", "丁"] {
        a_files.store().add_term(t, Source::Manual).unwrap();
    }
    assert_eq!(a.sync().unwrap().pushed, 4);

    // 被攻破的服务端：改一条的密文、把两条的密文对调
    let evil = rusqlite::Connection::open(&db).unwrap();
    let rows: Vec<(String, Vec<u8>)> = evil
        .prepare("SELECT rid, blob FROM records ORDER BY seq")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    let mut tampered = rows[0].1.clone();
    let n = tampered.len();
    tampered[n - 20] ^= 1;
    evil.execute(
        "UPDATE records SET blob = ?1 WHERE rid = ?2",
        rusqlite::params![tampered, rows[0].0],
    )
    .unwrap();
    evil.execute(
        "UPDATE records SET blob = ?1 WHERE rid = ?2",
        rusqlite::params![rows[2].1, rows[1].0],
    )
    .unwrap();
    evil.execute(
        "UPDATE records SET blob = ?1 WHERE rid = ?2",
        rusqlite::params![rows[1].1, rows[2].0],
    )
    .unwrap();

    let (b_files, mut b) = device(&net, &key, "B");
    let rb = b.sync().unwrap();
    assert_eq!((rb.rejected, rb.applied), (3, 1), "{rb:?}");
    assert_eq!(terms(&b_files).len(), 1, "只收下没被动过的那条");

    // 回放：A 删掉「丁」，B 收到删除；服务端之后把「丁」换回删除前的那份（新序号）
    let ding = rows[3].clone();
    let old: (i64, String, i64) = evil
        .query_row(
            "SELECT ver, device, deleted FROM records WHERE rid = ?1",
            [&ding.0],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    let st = a_files.store();
    st.delete_term(&st.term_id("丁").unwrap().unwrap()).unwrap();
    a.sync().unwrap();
    b.sync().unwrap();
    assert!(!terms(&b_files).contains(&"丁".to_string()));
    evil.execute(
        "UPDATE records SET seq = (SELECT head + 1 FROM spaces), ver = ?1, device = ?2, deleted = ?3, blob = ?4 WHERE rid = ?5",
        rusqlite::params![old.0, old.1, old.2, ding.1, ding.0],
    )
    .unwrap();
    evil.execute("UPDATE spaces SET head = head + 1", [])
        .unwrap();
    let rb = b.sync().unwrap();
    assert_eq!(rb.applied, 0, "{rb:?}");
    assert!(
        !terms(&b_files).contains(&"丁".to_string()),
        "旧版本没有盖掉删除"
    );
    // 冒充成更新的版本：关联数据里绑了版本号，解不开
    evil.execute(
        "UPDATE records SET seq = (SELECT head + 1 FROM spaces), ver = ver + (1 << 40) WHERE rid = ?1",
        [&ding.0],
    )
    .unwrap();
    evil.execute("UPDATE spaces SET head = head + 1", [])
        .unwrap();
    let rb = b.sync().unwrap();
    assert_eq!((rb.rejected, rb.applied), (1, 0), "{rb:?}");
    assert!(!terms(&b_files).contains(&"丁".to_string()));
    // A 自己的数据没受影响
    assert_eq!(terms(&a_files).len(), 3);
}
