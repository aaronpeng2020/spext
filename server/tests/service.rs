//! 参考服务端自己的防护（不是协议要求的部分）：频率上限、认证失败按 IP 封、存储配额、邀请码、空间数和设备数上限、
//! 服务端只存密文。直接在进程内调服务（不走 HTTP），时间可拨。

#![allow(clippy::field_reassign_with_default)] // 测试里改默认配置的一两项

mod common;

use common::InProc;
use spext_sync::key::{hex, SyncKey};
use spext_sync::protocol::{code, PushRecord};
use spext_sync::transport::{b64, Api, ApiError};
use spext_sync_server::service::{Config, Service};
use spext_sync_server::store::Store;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::Arc;

struct Env {
    svc: Arc<Service>,
    now: Arc<AtomicI64>,
    net: Arc<InProc>,
}

fn env(config: Config) -> Env {
    let now = Arc::new(AtomicI64::new(1_000_000));
    let n = now.clone();
    let svc = Arc::new(Service::new(
        Store::open_in_memory().unwrap(),
        config,
        Arc::new(move || n.load(Ordering::SeqCst)),
    ));
    Env {
        net: Arc::new(InProc::new(svc.clone())),
        svc,
        now,
    }
}

fn random_hex() -> String {
    let mut b = [0u8; 16];
    getrandom(&mut b);
    hex(&b)
}

fn getrandom(b: &mut [u8]) {
    // 测试里够用的随机数
    let k = SyncKey::generate();
    b.copy_from_slice(&k.as_bytes()[..b.len()]);
}

impl Env {
    fn api(&self, key: &SyncKey, invite: Option<&str>) -> Api {
        let d = key.derive();
        Api::new(
            "http://test",
            self.net.clone(),
            &d.space_hex(),
            &d.auth_token(),
            &random_hex(),
        )
        .with_invite(invite.map(str::to_string))
    }
}

fn code_of<T: std::fmt::Debug>(r: Result<T, ApiError>) -> (u16, String, Option<u64>) {
    match r {
        Err(ApiError::Status {
            status,
            code,
            retry_after,
            ..
        }) => (status, code, retry_after),
        other => panic!("expected an error, got {other:?}"),
    }
}

fn rec(ver: u64, size: usize) -> PushRecord {
    PushRecord {
        rid: random_hex(),
        ver,
        deleted: false,
        blob: b64(&vec![1u8; size]),
    }
}

#[test]
fn per_space_rate_limit_with_retry_after() {
    let mut c = Config::default();
    c.limits.rate_per_minute = 5;
    let e = env(c);
    let k = SyncKey::generate();
    let api = e.api(&k, None);
    api.register(b"d").unwrap(); // 1
    for _ in 0..4 {
        api.pull(0, 10).unwrap();
    }
    let (status, code, retry) = code_of(api.pull(0, 10));
    assert_eq!((status, code.as_str()), (429, code::RATE_LIMITED));
    assert!(retry.is_some_and(|s| (1..=60).contains(&s)));
    // 别的空间不受影响
    let other = e.api(&SyncKey::generate(), None);
    other.register(b"d").unwrap();
    // 一分钟后恢复
    e.now.fetch_add(60_000, Ordering::SeqCst);
    api.pull(0, 10).unwrap();
}

#[test]
fn repeated_auth_failures_block_the_ip() {
    let mut c = Config::default();
    c.auth_failures_per_ip = 5;
    let e = env(c);
    let k = SyncKey::generate();
    let good = e.api(&k, None);
    good.register(b"d").unwrap();
    let d = k.derive();
    let wrong = SyncKey::generate().derive().auth_token();
    let bad = Api::new(
        "http://test",
        e.net.clone(),
        &d.space_hex(),
        &wrong,
        good.device(),
    );
    for _ in 0..5 {
        assert_eq!(code_of(bad.pull(0, 1)).0, 401);
    }
    // 封了：连对的凭证也先回 429（同一个 IP）
    let (status, _, retry) = code_of(good.pull(0, 1));
    assert_eq!(status, 429);
    assert!(retry.is_some());
    e.now.fetch_add(10 * 60_000, Ordering::SeqCst);
    good.pull(0, 1).unwrap();
}

#[test]
fn storage_quota_rejects_the_whole_batch() {
    let mut c = Config::default();
    c.limits.quota_bytes = 10_000;
    c.limits.quota_records = 50;
    let e = env(c);
    let api = e.api(&SyncKey::generate(), None);
    api.register(b"d").unwrap();
    api.push((0..4).map(|i| rec(i + 1, 2_000)).collect())
        .unwrap();
    let (status, code, _) = code_of(api.push(vec![rec(1, 1_000), rec(1, 2_000)]));
    assert_eq!((status, code.as_str()), (507, code::QUOTA_EXCEEDED));
    let st = api.status().unwrap();
    assert_eq!(
        (st.records, st.bytes),
        (4, 8_000),
        "nothing of the failed batch was stored"
    );
    // 条数上限
    let small: Vec<PushRecord> = (0..46).map(|i| rec(i + 1, 10)).collect();
    api.push(small).unwrap();
    assert_eq!(code_of(api.push(vec![rec(1, 10)])).0, 507);
    // 更新已有的、变小的不受限
    let st = api.status().unwrap();
    assert_eq!(st.records, 50);
}

#[test]
fn invite_code_and_space_limit() {
    let mut c = Config::default();
    c.invite = Some("open-sesame".into());
    c.max_spaces = 2;
    let e = env(c);
    let no = e.api(&SyncKey::generate(), None);
    assert_eq!(code_of(no.register(b"d")).1, code::INVITE_REQUIRED);
    let wrong = e.api(&SyncKey::generate(), Some("guess"));
    assert_eq!(code_of(wrong.register(b"d")).1, code::INVITE_REQUIRED);
    let k1 = SyncKey::generate();
    e.api(&k1, Some("open-sesame")).register(b"d").unwrap();
    // 加入已有的空间不要邀请码
    e.api(&k1, None).register(b"d2").unwrap();
    e.api(&SyncKey::generate(), Some("open-sesame"))
        .register(b"d")
        .unwrap();
    let third = e.api(&SyncKey::generate(), Some("open-sesame"));
    assert_eq!(code_of(third.register(b"d")).1, code::TOO_MANY_SPACES);
    assert!(e.svc.info().invite_required);
}

#[test]
fn device_limit() {
    let mut c = Config::default();
    c.limits.max_devices = 2;
    let e = env(c);
    let k = SyncKey::generate();
    e.api(&k, None).register(b"1").unwrap();
    e.api(&k, None).register(b"2").unwrap();
    assert_eq!(
        code_of(e.api(&k, None).register(b"3")).1,
        code::TOO_MANY_DEVICES
    );
}

#[test]
fn the_server_only_stores_ciphertext_and_a_hash_of_the_credential() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("s.db");
    let now = Arc::new(AtomicI64::new(1));
    let n = now.clone();
    let svc = Arc::new(Service::new(
        Store::open(&db).unwrap(),
        Config::default(),
        Arc::new(move || n.load(Ordering::SeqCst)),
    ));
    let net = Arc::new(InProc::new(svc));
    let key = SyncKey::generate();
    let d = key.derive();
    let api = Api::new(
        "http://t",
        net,
        &d.space_hex(),
        &d.auth_token(),
        &random_hex(),
    );
    api.register(b"opaque").unwrap();
    api.push(vec![rec(5, 100)]).unwrap();
    let conn = rusqlite::Connection::open(&db).unwrap();
    let stored: Vec<u8> = conn
        .query_row("SELECT auth_hash FROM spaces", [], |r| r.get(0))
        .unwrap();
    assert_eq!(stored.len(), 32);
    assert_ne!(
        stored,
        d.auth.to_vec(),
        "the credential itself is not stored"
    );
    // 服务端库里找不到加密密钥、凭证
    let bytes = std::fs::read(&db).unwrap();
    for secret in [&d.enc[..], &d.auth[..], &d.rid[..], &key.as_bytes()[..]] {
        assert!(!bytes.windows(32).any(|w| w == secret));
    }
}
