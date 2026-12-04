//! 不可信的服务端和不可信的同空间设备：
//!
//! - 直接改服务端的库，模拟被攻破的服务端篡改、调包、回放旧版本、丢数据、伪造设备；
//! - 包一层会改响应的网络（[`common::Tamper`]），模拟恶意的服务端报奇怪的限制、时间、分页；
//! - 拿着同步密钥直接推构造的记录（[`common::Attacker`]），模拟拿到同步码的人。
//!
//! 安全审查（docs/m5.md「安全审查和修复」）里每一条的回归测试大多在这里。

mod common;

use common::{
    account, add_entry, device_on, entry_body, in_proc, now_ms, now_ver, patch_json, server_error,
    snapshot, Attacker, DeviceFiles, InProc, Tamper,
};
use serde_json::json;
use spext_core::lexicon::Source;
use spext_sync::hlc::{self, ManualClock, SystemClock};
use spext_sync::local::history::is_safe_file_name;
use spext_sync::transport::{ApiError, RawRequest, RawResponse};
use spext_sync::{Account, Engine, JoinOptions, SyncError, SyncKey};
use spext_sync_server::service::{Config, Service};
use spext_sync_server::store::Store;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

const DAY: i64 = 24 * 3600 * 1000;

fn term_body(t: &str) -> serde_json::Value {
    json!({"term": t, "pinyin": "", "weight": 1.0, "source": "manual",
           "created_at": 1, "updated_at": 1, "deleted": false})
}

/// 文件库的服务端（测试里要直接改它的库）。
fn file_server(dir: &std::path::Path) -> (Arc<InProc>, std::path::PathBuf) {
    let db = dir.join("server.db");
    let svc = Arc::new(Service::new(
        Store::open(&db).unwrap(),
        Config::default(),
        spext_sync_server::service::system_clock(),
    ));
    (Arc::new(InProc::new(svc)), db)
}

/// 绕过服务端的检查，直接把一条记录写进它的库（新序号）。
fn inject(db: &std::path::Path, space: &str, r: &spext_sync::protocol::PushRecord, dev: &str) {
    let c = rusqlite::Connection::open(db).unwrap();
    let blob = spext_sync::transport::unb64(&r.blob).unwrap();
    c.execute("UPDATE spaces SET head = head + 1 WHERE id = ?1", [space])
        .unwrap();
    c.execute(
        "INSERT OR REPLACE INTO records (space, rid, seq, ver, device, deleted, blob)
         VALUES (?1, ?2, (SELECT head FROM spaces WHERE id = ?1), ?3, ?4, ?5, ?6)",
        rusqlite::params![space, r.rid, r.ver as i64, dev, r.deleted, blob],
    )
    .unwrap();
}

fn file_names(files: &DeviceFiles) -> Vec<String> {
    let mut v: Vec<String> = files
        .history()
        .prepare("SELECT file_name FROM transcription_history")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    v.sort();
    v
}

fn device(net: &Arc<InProc>, key: &SyncKey, name: &str) -> (DeviceFiles, Engine) {
    let files = DeviceFiles::new();
    let mut e = Engine::open(&files.paths(), net.clone(), Arc::new(SystemClock), None).unwrap();
    e.set_account(Account {
        server: "http://127.0.0.1".into(),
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

// ---------------------------------------------------------------------------
// 审查第 1 条：远端的文件名
// ---------------------------------------------------------------------------

#[test]
fn a_remote_file_name_cannot_escape_the_recordings_dir() {
    let net = in_proc();
    let key = SyncKey::generate();
    let a = Attacker::new(net.clone(), &key);
    let ids: Vec<String> = (1..=6)
        .map(|i| format!("0190a0a0-0000-7000-8000-00000000000{i}"))
        .collect();
    let names = [
        "../../../../etc/x",
        "/etc/passwd",
        "C:\\Windows\\win.ini",
        "a\u{0}b.wav",
        "CON",
        "handy-1760000000.wav",
    ];
    let v0 = now_ver();
    a.push(
        ids.iter()
            .zip(names)
            .enumerate()
            .map(|(i, (id, n))| a.rec("entry", id, Some(entry_body(n, n)), v0 + i as u64))
            .collect(),
    );
    // 主键不是 UUID 的不收（它会拼进本机生成的文件名）
    a.push(vec![
        a.rec("entry", "../../x", Some(entry_body("ok.wav", "bad id")), v0 + 10),
        a.rec(
            "entry_edit",
            "../../x",
            Some(json!({"edited_text": "x", "source": "history", "created_at": 1, "updated_at": 1, "deleted": false})),
            v0 + 11,
        ),
    ]);
    let (files, mut v) = device_on(net.clone(), &key, Arc::new(SystemClock));
    let r = v.sync().unwrap();
    assert_eq!((r.applied, r.rejected), (6, 2), "{r:?}");
    let mut expected: Vec<String> = ids[..5].iter().map(|id| format!("sync-{id}.wav")).collect();
    expected.push("handy-1760000000.wav".into());
    expected.sort();
    assert_eq!(file_names(&files), expected, "不合法的文件名换成本机生成的");
    // 删除时告诉应用去删的只有这些合法的名字
    a.push(
        ids.iter()
            .map(|id| a.rec("entry", id, None, v0 + 100))
            .collect(),
    );
    let r = v.sync().unwrap();
    let mut removed = r.removed_files.clone();
    removed.sort();
    assert_eq!(removed, expected);
    assert!(removed.iter().all(|f| is_safe_file_name(f)));
    assert!(file_names(&files).is_empty());
}

// ---------------------------------------------------------------------------
// 审查第 3 条：加入前预览、可以不上传已有数据
// ---------------------------------------------------------------------------

#[test]
fn joining_previews_and_can_skip_existing_data() {
    let net = in_proc();
    let files = DeviceFiles::new();
    let docs = spext_sync::docs::SharedDocs::default();
    docs.0
        .lock()
        .unwrap()
        .items
        .insert(("mode".into(), "m1".into()), json!({"name": "我的模式"}));
    let mut v = Engine::open(
        &files.paths(),
        net.clone(),
        Arc::new(SystemClock),
        Some(Box::new(docs.clone())),
    )
    .unwrap();
    for t in ["私人的词", "另一个"] {
        files.store().add_term(t, Source::Manual).unwrap();
    }
    add_entry(&files.history(), "handy-1.wav", 1, "私人的一句话");
    // 别人给的二维码：他的密钥、他的服务器
    let theirs = SyncKey::generate();
    let mut acct = account(&theirs, "我的电脑");
    acct.server = "https://sync.evil.example".into();
    let p = v.preview_join(&acct).unwrap();
    assert_eq!(
        (p.host.as_str(), p.secure, p.same_space),
        ("sync.evil.example", true, false)
    );
    assert_eq!(p.local_records, 4, "两个词、一条历史、一个模式: {p:?}");
    // 预览不改任何东西
    assert_eq!(v.status().unwrap().space, "");
    // 不安全的地址在预览时就拒绝
    acct.server = "http://sync.evil.example".into();
    assert!(matches!(
        v.preview_join(&acct),
        Err(SyncError::BadServer(_))
    ));

    // 确认加入，但不上传已有数据
    v.join(
        account(&theirs, "我的电脑"),
        JoinOptions {
            upload_existing: false,
        },
    )
    .unwrap();
    let r = v.sync().unwrap();
    assert_eq!(r.pushed, 0, "{r:?}");
    let watcher = Attacker::new(net.clone(), &theirs);
    assert_eq!(
        watcher.api.status().unwrap().records,
        0,
        "服务端什么都没收到"
    );
    // 之后的改动照常同步
    files
        .store()
        .add_term("加入后加的", Source::Manual)
        .unwrap();
    assert_eq!(v.sync().unwrap().pushed, 1);
    // 用户之后决定上传
    v.upload_existing().unwrap();
    let r = v.sync().unwrap();
    assert_eq!(r.pushed, 4, "{r:?}");
    let (other_files, mut other) = device_on(net.clone(), &theirs, Arc::new(SystemClock));
    other.sync().unwrap();
    assert_eq!(snapshot(&other_files).terms.len(), 3);
}

// ---------------------------------------------------------------------------
// 审查第 4 条：换密钥时旧空间关不掉、本机被撤销
// ---------------------------------------------------------------------------

#[test]
fn rotation_keeps_retrying_to_close_the_old_space() {
    let net = in_proc();
    let key = SyncKey::generate();
    let old_space = key.derive().space_hex();
    // 关旧空间的请求先失败两次（服务端出错）
    let fail_deletes = Arc::new(AtomicU32::new(2));
    let f = fail_deletes.clone();
    let t = Tamper::blocking(net.clone(), move |req: &RawRequest| {
        if req.method == "DELETE" && req.path.ends_with(&old_space) && f.load(Ordering::SeqCst) > 0
        {
            f.fetch_sub(1, Ordering::SeqCst);
            return Some(server_error());
        }
        None
    });
    let (files, mut a) = device_on(t.clone(), &key, Arc::new(SystemClock));
    files.store().add_term("词", Source::Manual).unwrap();
    a.sync().unwrap();
    let (_bf, mut b) = device_on(net.clone(), &key, Arc::new(SystemClock));
    b.sync().unwrap();

    let rot = a.rotate().unwrap();
    assert!(rot.error.is_none(), "{rot:?}");
    assert!(!rot.old_space_closed, "第一次没关掉，要明确告诉调用方");
    assert_eq!(rot.report.as_ref().unwrap().old_spaces_open, 1);
    b.sync().expect("旧空间还开着");
    // 之后的同步接着关（记在 sync.db 里，重开引擎也一样）
    drop(a);
    let mut a = Engine::open(&files.paths(), t.clone(), Arc::new(SystemClock), None).unwrap();
    a.set_account(account(&rot.pairing.key, "A")).unwrap();
    assert_eq!(a.sync().unwrap().old_spaces_open, 1);
    assert_eq!(a.sync().unwrap().old_spaces_open, 0);
    assert_eq!(b.sync().unwrap_err(), SyncError::SpaceClosed);
}

#[test]
fn rotation_still_works_after_this_device_was_revoked() {
    let net = in_proc();
    let key = SyncKey::generate();
    let (fa, mut a) = device_on(net.clone(), &key, Arc::new(SystemClock));
    fa.store().add_term("A 的词", Source::Manual).unwrap();
    a.sync().unwrap();
    let (_fb, mut b) = device_on(net.clone(), &key, Arc::new(SystemClock));
    b.sync().unwrap();
    // 有人（拿着同步码的人，或者另一台设备）把 A 撤销了
    let me = a.status().unwrap().device;
    b.revoke(&me).unwrap();
    assert_eq!(a.sync().unwrap_err(), SyncError::Revoked);
    // A 照样能换密钥，并且把旧空间关掉（换一个设备 id 注册后再关）
    let rot = a.rotate().unwrap();
    assert!(rot.error.is_none() && rot.old_space_closed, "{rot:?}");
    assert_eq!(b.sync().unwrap_err(), SyncError::SpaceClosed);
    // 新空间里有 A 的数据
    let (fc, mut c) = device_on(net.clone(), &rot.pairing.key, Arc::new(SystemClock));
    c.sync().unwrap();
    assert_eq!(snapshot(&fc).terms.len(), 1);
}

#[test]
fn rotation_whose_new_space_did_not_finish_hands_back_the_new_key() {
    let net = in_proc();
    let key = SyncKey::generate();
    let old_space = key.derive().space_hex();
    let fail = Arc::new(AtomicBool::new(false));
    let f = fail.clone();
    let os = old_space.clone();
    let t = Tamper::blocking(net.clone(), move |req: &RawRequest| {
        (f.load(Ordering::SeqCst) && req.path.ends_with("/push") && !req.path.contains(&os))
            .then(server_error)
    });
    let (files, mut a) = device_on(t.clone(), &key, Arc::new(SystemClock));
    files.store().add_term("词", Source::Manual).unwrap();
    a.sync().unwrap();
    fail.store(true, Ordering::SeqCst);
    let rot = a.rotate().unwrap();
    assert!(
        rot.error.as_ref().is_some_and(|e| e.is_transient()),
        "{rot:?}"
    );
    assert!(!rot.old_space_closed);
    // 旧空间没关（新空间还没推完）
    let watcher = Attacker::new(net.clone(), &key);
    assert_eq!(watcher.api.status().unwrap().records, 1);
    // 网络好了，下一次同步推完新空间、再关旧空间
    fail.store(false, Ordering::SeqCst);
    let r = a.sync().unwrap();
    assert_eq!((r.pushed, r.old_spaces_open), (1, 0), "{r:?}");
    assert!(matches!(
        watcher.api.status(),
        Err(ApiError::Status { status: 410, .. })
    ));
}

// ---------------------------------------------------------------------------
// 审查第 5 条：一条写不进本地库的记录
// ---------------------------------------------------------------------------

#[test]
fn a_record_that_cannot_be_written_locally_does_not_block_sync() {
    let net = in_proc();
    let key = SyncKey::generate();
    let a = Attacker::new(net.clone(), &key);
    let (files, mut v) = device_on(net.clone(), &key, Arc::new(SystemClock));
    // 本机库里写不进去的一条（用触发器模拟：约束冲突、坏数据都是这一类）
    let lex = rusqlite::Connection::open(files.dir.path().join("spext.db")).unwrap();
    lex.execute_batch(
        "CREATE TRIGGER boom BEFORE INSERT ON lexicon WHEN NEW.term = '炸'
         BEGIN SELECT RAISE(ABORT, 'boom'); END;",
    )
    .unwrap();
    let id = "0190a0a0-0000-7000-8000-0000000000aa";
    let v0 = now_ver();
    a.push(vec![
        a.rec("term", "炸", Some(term_body("炸")), v0),
        a.rec("term", "好", Some(term_body("好")), v0 + 1),
        // 原来的触发点：文件名里有 NUL 的条目，之后被删除（拼进 SQL 的字符串被截断）
        a.rec("entry", id, Some(entry_body("a\u{0}b.wav", "x")), v0 + 2),
    ]);
    let r = v.sync().unwrap();
    assert_eq!((r.failed, r.applied), (1, 2), "{r:?}");
    let terms =
        |f: &DeviceFiles| -> Vec<String> { snapshot(f).terms.into_iter().map(|t| t.0).collect() };
    assert_eq!(terms(&files), vec!["好".to_string()]);
    let st = v.status().unwrap();
    assert_eq!(
        (st.cursor, st.pending_pull),
        (3, 1),
        "游标照样往前，失败的那条放进待处理"
    );
    a.push(vec![a.rec("entry", id, None, v0 + 3)]);
    let r = v.sync().unwrap();
    assert_eq!((r.applied, r.failed), (1, 1), "{r:?}");
    // 别的设备不受影响
    let (_f2, mut other) = device_on(net.clone(), &key, Arc::new(SystemClock));
    other.sync().unwrap();
    // 问题没了（升级了、或者本来就是暂时的），下一次同步补上
    lex.execute_batch("DROP TRIGGER boom").unwrap();
    let r = v.sync().unwrap();
    assert_eq!((r.failed, r.applied), (0, 1), "{r:?}");
    assert_eq!(terms(&files), vec!["好".to_string(), "炸".to_string()]);
    assert_eq!(v.status().unwrap().pending_pull, 0);
}

// ---------------------------------------------------------------------------
// 审查第 6 条：版本号的上界
// ---------------------------------------------------------------------------

#[test]
fn far_future_records_are_quarantined_and_do_not_drag_the_clock() {
    let dir = tempfile::tempdir().unwrap();
    let (net, db) = file_server(dir.path());
    let key = SyncKey::generate();
    let space = key.derive().space_hex();
    let a = Attacker::new(net.clone(), &key);
    let clock = ManualClock::new(now_ms());
    let (files, mut v) = device_on(net.clone(), &key, Arc::new(clock.clone()));
    v.sync().unwrap();
    // 参考服务端拒收超前的（service.rs 里测），这里绕过它直接写进库：模拟不检查上界的服务端
    let dev = spext_sync::key::hex(&a.dev);
    inject(
        &db,
        &space,
        &a.rec(
            "term",
            "远",
            Some(term_body("远")),
            hlc::from_ms(now_ms() + 10 * DAY),
        ),
        &dev,
    );
    inject(
        &db,
        &space,
        &a.rec("term", "极", Some(term_body("极")), i64::MAX as u64),
        &dev,
    );
    let r = v.sync().unwrap();
    assert_eq!((r.quarantined, r.applied), (2, 0), "{r:?}");
    // 时钟没被拖过去：本机新的改动还是现在的版本号；触发器里的时钟还是整数
    files.store().add_term("本地", Source::Manual).unwrap();
    v.sync().unwrap();
    let ver = v.row_meta("term", "本地").unwrap().unwrap().ver;
    assert!(hlc::to_ms(ver) < now_ms() + 60_000, "{ver}");
    let lex = rusqlite::Connection::open(files.dir.path().join("spext.db")).unwrap();
    let t: String = lex
        .query_row("SELECT typeof(hlc) FROM spext_sync_ctl", [], |r| r.get(0))
        .unwrap();
    assert_eq!(t, "integer");
    // 本机时间赶上以后合并（2^63−1 那条永远赶不上，一直隔离着）
    clock.advance(11 * DAY);
    let r = v.sync().unwrap();
    assert_eq!((r.applied, r.quarantined), (1, 1), "{r:?}");
}

#[test]
fn a_device_whose_clock_was_ahead_recovers_after_the_clock_is_fixed() {
    let net = in_proc();
    let key = SyncKey::generate();
    let clock = ManualClock::new(now_ms() + 3 * DAY);
    let (files, mut v) = device_on(net.clone(), &key, Arc::new(clock.clone()));
    v.set_fake_db_time(Some(now_ms() + 3 * DAY)).unwrap();
    files
        .store()
        .add_term("钟快时加的", Source::Manual)
        .unwrap();
    // 钟快了一天以上：推不上去，明确告诉用户（永久错误，不自动重试）
    let err = v.sync().unwrap_err();
    assert_eq!(err, SyncError::ClockAhead);
    assert!(!err.is_transient());
    // 钟调回来以后，那条用新的版本号推上去
    clock.set(now_ms());
    v.set_fake_db_time(None).unwrap();
    let r = v.sync().unwrap();
    assert_eq!(r.pushed, 1, "{r:?}");
    let ver = v.row_meta("term", "钟快时加的").unwrap().unwrap().ver;
    assert!(hlc::to_ms(ver) < now_ms() + 60_000);
    let (fb, mut b) = device_on(net.clone(), &key, Arc::new(SystemClock));
    b.sync().unwrap();
    assert_eq!(snapshot(&fb).terms.len(), 1);
}

// ---------------------------------------------------------------------------
// 审查第 8、9 条：服务端报的限制、时间
// ---------------------------------------------------------------------------

#[test]
fn hostile_limits_and_server_times_do_not_panic_or_drop_changes() {
    for (field, val) in [
        ("max_body_bytes", json!(0)),
        ("max_record_bytes", json!(0)),
        ("max_push_records", json!(0)),
    ] {
        let net = in_proc();
        let t = Tamper::new(net, move |req: &RawRequest, r: &mut RawResponse| {
            if req.path == "/v1/info" {
                patch_json(r, |v| v["limits"][field] = val.clone());
            }
        });
        let (files, mut v) = device_on(t, &SyncKey::generate(), Arc::new(SystemClock));
        files.store().add_term("词", Source::Manual).unwrap();
        let err = v.sync().unwrap_err();
        assert!(
            matches!(err, SyncError::Api(ApiError::Decode(_))),
            "{field}: {err:?}"
        );
        assert!(!err.is_transient());
        assert_eq!(v.status().unwrap().pending_push, 1, "{field}: 改动没被扔掉");
    }
    for (path, field, val) in [
        (
            "/v1/info",
            "limits",
            json!({"max_body_bytes": u64::MAX, "max_record_bytes": u64::MAX,
            "max_push_records": u32::MAX, "max_pull_records": u32::MAX, "max_devices": 32,
            "quota_bytes": u64::MAX, "quota_records": u64::MAX, "rate_per_minute": 600}),
        ),
        ("/pull", "server_time", json!(i64::MIN)),
        ("/pull", "server_time", json!(i64::MAX)),
        ("/push", "server_time", json!(i64::MIN)),
    ] {
        let net = in_proc();
        let t = Tamper::new(net, move |req: &RawRequest, r: &mut RawResponse| {
            if req.path.ends_with(path) && r.status == 200 {
                patch_json(r, |v| v[field] = val.clone());
            }
        });
        let (files, mut v) = device_on(t, &SyncKey::generate(), Arc::new(SystemClock));
        files.store().add_term("词", Source::Manual).unwrap();
        // 不 panic（调试构建里溢出会 panic）；时间离谱时报「钟快」或照常同步
        match v.sync() {
            Ok(r) => assert_eq!(r.pushed, 1, "{path} {field}"),
            Err(e) => assert_eq!(e, SyncError::ClockAhead, "{path} {field}"),
        }
    }
}

#[test]
fn too_large_records_stay_pending_until_the_server_allows_them() {
    let net = in_proc();
    let key = SyncKey::generate();
    let strict = Arc::new(AtomicBool::new(true));
    let s2 = strict.clone();
    let t = Tamper::new(net.clone(), move |req: &RawRequest, r: &mut RawResponse| {
        if req.path == "/v1/info" && s2.load(Ordering::SeqCst) {
            patch_json(r, |v| v["limits"]["max_record_bytes"] = json!(64 * 1024));
        }
    });
    let (files, mut v) = device_on(t.clone(), &key, Arc::new(SystemClock));
    add_entry(&files.history(), "handy-1.wav", 1, &"长".repeat(40_000));
    files.store().add_term("短", Source::Manual).unwrap();
    for _ in 0..2 {
        let r = v.sync().unwrap();
        assert_eq!(r.too_large, 1, "{r:?}");
        assert_eq!(v.status().unwrap().pending_push, 1, "太大的那条还在待推送");
    }
    // 服务端放宽了：重开（或者一小时后）拿到新的限制，推上去
    strict.store(false, Ordering::SeqCst);
    drop(v);
    let mut v = Engine::open(&files.paths(), t, Arc::new(SystemClock), None).unwrap();
    v.set_account(account(&key, "dev")).unwrap();
    let r = v.sync().unwrap();
    assert_eq!((r.too_large, r.pushed), (0, 1), "{r:?}");
}

// ---------------------------------------------------------------------------
// 审查第 10 条：拉取没有进展
// ---------------------------------------------------------------------------

#[test]
fn a_server_that_makes_no_progress_is_detected() {
    let net = in_proc();
    let key = SyncKey::generate();
    let a = Attacker::new(net.clone(), &key);
    a.push(vec![a.rec("term", "一", Some(term_body("一")), now_ver())]);
    // 恶意的服务端：每次都回同一页，说「还有」
    let saved: Arc<Mutex<Option<Vec<u8>>>> = Arc::default();
    let t = Tamper::new(net.clone(), move |req: &RawRequest, r: &mut RawResponse| {
        if req.path.contains("/pull") {
            let mut s = saved.lock().unwrap();
            if s.is_none() {
                patch_json(r, |v| v["more"] = json!(true));
                *s = Some(r.body.clone());
            }
            r.body = s.clone().unwrap();
        }
    });
    let (_f, mut v) = device_on(t.clone(), &key, Arc::new(SystemClock));
    let err = v.sync().unwrap_err();
    assert!(
        matches!(&err, SyncError::Api(ApiError::Decode(m)) if m.contains("no progress")),
        "{err:?}"
    );
    assert!(
        t.inner.svc.config.limits.rate_per_minute > 10,
        "没有靠服务端的限流停下"
    );

    // 页数上限：一次同步最多拉这么多页，剩下的下次接着拉
    for i in 0..6 {
        a.push(vec![a.rec(
            "term",
            &format!("词{i}"),
            Some(term_body(&format!("词{i}"))),
            now_ver() + i,
        )]);
    }
    let (f2, mut w) = device_on(net.clone(), &key, Arc::new(SystemClock));
    w.options.page_size = 2;
    w.options.max_pull_pages = 1;
    let mut total = 0;
    for _ in 0..10 {
        let r = w.sync().unwrap();
        assert!(r.pulled <= 2, "{r:?}");
        total += r.pulled;
        if total >= 7 {
            break;
        }
    }
    assert_eq!(snapshot(&f2).terms.len(), 7);
}

// ---------------------------------------------------------------------------
// 审查第 11、14 条：不认识的集合、密文格式不丢
// ---------------------------------------------------------------------------

#[test]
fn unknown_collections_and_ciphertext_formats_are_kept_beyond_30_days() {
    let net = in_proc();
    let key = SyncKey::generate();
    let a = Attacker::new(net.clone(), &key);
    let mut future = a.rec("term", "新格式", Some(term_body("新格式")), now_ver());
    let mut blob = spext_sync::transport::unb64(&future.blob).unwrap();
    blob[0] = 2;
    future.blob = spext_sync::transport::b64(&blob);
    a.push(vec![
        a.rec("future_thing", "k", Some(json!({"x": 1})), now_ver() + 1),
        future,
    ]);
    let clock = ManualClock::new(now_ms());
    let (_f, mut v) = device_on(net.clone(), &key, Arc::new(clock.clone()));
    let r = v.sync().unwrap();
    assert_eq!((r.deferred, r.rejected), (2, 0), "{r:?}");
    assert_eq!(v.status().unwrap().cursor, 2, "游标照样往前");
    clock.advance(40 * DAY);
    let r = v.sync().unwrap();
    assert_eq!(r.deferred, 2, "{r:?}");
    assert_eq!(v.status().unwrap().pending_pull, 2);
}

// ---------------------------------------------------------------------------
// 审查怀疑的：服务端回退后别的设备先把 head 顶回去
// ---------------------------------------------------------------------------

#[test]
fn a_restored_server_is_detected_even_after_new_writes() {
    let dir = tempfile::tempdir().unwrap();
    let (net, db) = file_server(dir.path());
    let key = SyncKey::generate();
    let space = key.derive().space_hex();
    let (fa, mut a) = device_on(net.clone(), &key, Arc::new(SystemClock));
    let (fb, mut b) = device_on(net.clone(), &key, Arc::new(SystemClock));
    for t in ["一", "二", "三"] {
        fa.store().add_term(t, Source::Manual).unwrap();
    }
    a.sync().unwrap();
    for t in ["四", "五"] {
        fa.store().add_term(t, Source::Manual).unwrap();
    }
    a.sync().unwrap();
    b.sync().unwrap();
    assert_eq!(b.status().unwrap().cursor, 5);
    // 服务端从备份恢复：丢了序号 4、5（「四」「五」），head 回到 3
    let c = rusqlite::Connection::open(&db).unwrap();
    c.execute("DELETE FROM records WHERE space = ?1 AND seq > 3", [&space])
        .unwrap();
    c.execute(
        "UPDATE spaces SET head = 3, records = 3 WHERE id = ?1",
        [&space],
    )
    .unwrap();
    // 在 A、B 同步之前，另一台设备写了三条：序号 4、5、6 被重新用掉，head 又回到游标之上
    let d = Attacker::new(net.clone(), &key);
    let v0 = now_ver();
    d.push(vec![
        d.rec("term", "六", Some(term_body("六")), v0),
        d.rec("term", "七", Some(term_body("七")), v0 + 1),
        d.rec("term", "八", Some(term_body("八")), v0 + 2),
    ]);
    let rb = b.sync().unwrap();
    assert!(rb.rewound, "{rb:?}");
    let ra = a.sync().unwrap();
    assert!(ra.rewound, "{ra:?}");
    b.sync().unwrap();
    let sa = snapshot(&fa);
    assert_eq!(sa, snapshot(&fb));
    let terms: Vec<&str> = sa.terms.iter().map(|t| t.0.as_str()).collect();
    for t in ["一", "二", "三", "四", "五", "六", "七", "八"] {
        assert!(terms.contains(&t), "{t} missing: {terms:?}");
    }
    // 之后的增量同步照常，不会再误判
    assert!(!a.sync().unwrap().rewound);
    assert!(!b.sync().unwrap().rewound);
}

#[test]
fn a_server_that_keeps_rewinding_only_gets_one_full_upload_a_day() {
    let net = in_proc();
    let key = SyncKey::generate();
    let lie = Arc::new(AtomicBool::new(false));
    let l2 = lie.clone();
    let t = Tamper::new(net.clone(), move |req: &RawRequest, r: &mut RawResponse| {
        if l2.load(Ordering::SeqCst) && req.path.contains("/pull") {
            patch_json(r, |v| v["head"] = json!(0));
        }
    });
    let clock = ManualClock::new(now_ms());
    let (files, mut v) = device_on(t, &key, Arc::new(clock.clone()));
    for w in ["甲", "乙"] {
        files.store().add_term(w, Source::Manual).unwrap();
    }
    v.sync().unwrap();
    v.sync().unwrap();
    lie.store(true, Ordering::SeqCst);
    let r = v.sync().unwrap();
    assert!(r.rewound && r.duplicates == 2, "第一次照常全量重推: {r:?}");
    assert_eq!(v.sync().unwrap_err(), SyncError::ServerRewound);
    assert!(!SyncError::ServerRewound.is_transient());
    clock.advance(DAY + 1);
    assert!(v.sync().unwrap().rewound);
}

// ---------------------------------------------------------------------------
// 审查第 12 条：服务端伪造的设备
// ---------------------------------------------------------------------------

#[test]
fn devices_the_server_made_up_are_marked_unverified() {
    let dir = tempfile::tempdir().unwrap();
    let (net, db) = file_server(dir.path());
    let key = SyncKey::generate();
    let (_f, mut v) = device_on(net.clone(), &key, Arc::new(SystemClock));
    v.sync().unwrap();
    let c = rusqlite::Connection::open(&db).unwrap();
    c.execute(
        "INSERT INTO devices (space, id, info, created_at, last_seen) VALUES (?1, ?2, ?3, 1, 1)",
        rusqlite::params![
            key.derive().space_hex(),
            "ab".repeat(16),
            b"made up".to_vec()
        ],
    )
    .unwrap();
    let list = v.devices().unwrap();
    assert_eq!(list.len(), 2);
    let mine = list.iter().find(|d| d.this_device).unwrap();
    assert!(mine.verified && mine.name == "dev");
    let fake = list.iter().find(|d| !d.this_device).unwrap();
    assert!(!fake.verified && fake.name.is_empty());
}

// ---------------------------------------------------------------------------
// 审查第 2 条：引擎也不接受不安全的服务器地址
// ---------------------------------------------------------------------------

#[test]
fn the_engine_refuses_insecure_servers_unless_allowed() {
    let net = in_proc();
    let files = DeviceFiles::new();
    let mut e = Engine::open(&files.paths(), net, Arc::new(SystemClock), None).unwrap();
    let mut acct: Account = account(&SyncKey::generate(), "x");
    acct.server = "http://192.168.1.5:8787".into();
    assert!(matches!(
        e.set_account(acct.clone()),
        Err(SyncError::BadServer(_))
    ));
    assert_eq!(e.status().unwrap().space, "", "什么都没改");
    e.options.allow_insecure_http = true;
    e.set_account(acct).unwrap();
}

// ---------------------------------------------------------------------------
// 审查第 11 条：服务端回退后连一年以前的删除标记也重推（协议 §5.5）
// ---------------------------------------------------------------------------

#[test]
fn a_rewind_re_pushes_tombstones_older_than_a_year() {
    let dir = tempfile::tempdir().unwrap();
    let (net, db) = file_server(dir.path());
    let key = SyncKey::generate();
    let space = key.derive().space_hex();
    let long_ago = now_ms() - 2 * 365 * DAY;
    let clock = ManualClock::new(long_ago);
    let (files, mut v) = device_on(net.clone(), &key, Arc::new(clock.clone()));
    v.set_fake_db_time(Some(long_ago)).unwrap();
    add_entry(&files.history(), "handy-1.wav", 1, "两年前删掉的");
    v.sync().unwrap();
    // 用户删除（应用先调钩子再删行）
    let h = files.history();
    spext_sync::hooks::entry_deleted(&h, "handy-1.wav").unwrap();
    h.execute("DELETE FROM transcription_history", []).unwrap();
    assert_eq!(v.sync().unwrap().pushed, 1);
    v.set_fake_db_time(None).unwrap();
    clock.set(now_ms());
    // 服务端从很早的备份恢复：什么都没了
    let c = rusqlite::Connection::open(&db).unwrap();
    c.execute("DELETE FROM records WHERE space = ?1", [&space])
        .unwrap();
    c.execute(
        "UPDATE spaces SET head = 0, records = 0, tombstones = 0, bytes = 0 WHERE id = ?1",
        [&space],
    )
    .unwrap();
    let r = v.sync().unwrap();
    assert!(r.rewound && r.pushed == 1, "{r:?}");
    let deleted: i64 = c
        .query_row(
            "SELECT COUNT(*) FROM records WHERE space = ?1 AND deleted = 1",
            [&space],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(
        deleted, 1,
        "两年前的删除标记也重推了：别的设备上的那条不会因此复活"
    );
}
