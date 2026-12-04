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
fn repeated_auth_failures_block_only_failing_requests() {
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
    // 同一个 IP 又失败的：429，带 Retry-After
    let (status, _, retry) = code_of(bad.pull(0, 1));
    assert_eq!(status, 429);
    assert!(retry.is_some());
    // 凭证对的照常通过（同一个出口 IP 后面的别人不受影响），健康检查和 /v1/info 也是
    good.pull(0, 1).unwrap();
    good.info().unwrap();
    // 别的空间、别的设备也照常注册
    e.api(&SyncKey::generate(), None).register(b"x").unwrap();
    // 窗口过去以后失败的又是 401
    e.now.fetch_add(10 * 60_000, Ordering::SeqCst);
    assert_eq!(code_of(bad.pull(0, 1)).0, 401);
    good.pull(0, 1).unwrap();
}

#[test]
fn space_creation_is_rate_limited_per_ip_and_closed_spaces_are_bounded() {
    let mut c = Config::default();
    c.spaces_per_ip_per_hour = 3;
    c.max_closed_spaces = 2;
    let e = env(c);
    let mut keys = vec![];
    for _ in 0..3 {
        let k = SyncKey::generate();
        let api = e.api(&k, None);
        api.register(b"d").unwrap();
        // 建了马上关：关闭的空间那一行也有上限
        api.delete_space().unwrap();
        keys.push(k);
    }
    let (status, code, retry) = code_of(e.api(&SyncKey::generate(), None).register(b"d"));
    assert_eq!((status, code.as_str()), (429, code::RATE_LIMITED));
    assert!(retry.is_some_and(|s| s <= 3600));
    // 加入已有的空间不算新建
    let open = SyncKey::generate();
    e.now.fetch_add(60 * 60_000, Ordering::SeqCst);
    e.api(&open, None).register(b"d").unwrap();
    e.api(&open, None).register(b"d2").unwrap();
    // 关闭的空间最多留 2 个，新建空间时清掉最早关闭的：建第三个、建 open 时各清了一个，只剩最后关的那个。
    // 清掉的空间用旧密钥只会得到 401（不认识的空间），不再是 410
    let closed: Vec<bool> = keys
        .iter()
        .map(|k| {
            matches!(
                e.api(k, None).pull(0, 1),
                Err(ApiError::Status { status: 410, .. })
            )
        })
        .collect();
    assert_eq!(closed, vec![false, false, true], "{closed:?}");
}

#[test]
fn far_future_versions_are_refused() {
    let e = env(Config::default());
    let api = e.api(&SyncKey::generate(), None);
    api.register(b"d").unwrap();
    let now = e.now.load(Ordering::SeqCst);
    let ok = spext_sync::hlc::from_ms(now + spext_sync::hlc::MAX_FUTURE_MS);
    api.push(vec![rec(ok, 10)]).unwrap();
    for ver in [ok + (1 << 16), i64::MAX as u64] {
        let (status, code, _) = code_of(api.push(vec![rec(ver, 10)]));
        assert_eq!((status, code.as_str()), (400, code::CLOCK_AHEAD));
    }
    assert_eq!(api.status().unwrap().records, 1);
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
fn device_limit_counts_only_devices_that_are_not_revoked() {
    let mut c = Config::default();
    c.limits.max_devices = 2;
    let e = env(c);
    let k = SyncKey::generate();
    let first = e.api(&k, None);
    first.register(b"1").unwrap();
    let second = e.api(&k, None);
    second.register(b"2").unwrap();
    assert_eq!(
        code_of(e.api(&k, None).register(b"3")).1,
        code::TOO_MANY_DEVICES
    );
    // 撤销一台就空出一个名额；撤销的那台还是进不来
    first.revoke(second.device()).unwrap();
    let third = e.api(&k, None);
    third.register(b"3").unwrap();
    assert_eq!(code_of(second.register(b"2")).1, code::DEVICE_REVOKED);
    first.revoke(third.device()).unwrap();
    // 连撤销的一起，总数最多是上限的 4 倍（撤销的那一行要留着，免得它重新注册）
    let mut last = e.api(&k, None);
    let mut n = 3;
    loop {
        match last.register(b"x") {
            Ok(_) => {
                first.revoke(last.device()).unwrap();
                n += 1;
                last = e.api(&k, None);
            }
            Err(err) => {
                assert_eq!(code_of::<()>(Err(err)).1, code::TOO_MANY_DEVICES);
                break;
            }
        }
        assert!(n <= 8, "no cap on revoked devices");
    }
    assert_eq!(n, 8);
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

#[test]
fn closing_a_space_leaves_no_ciphertext_on_disk() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("s.db");
    let svc = Arc::new(Service::new(
        Store::open(&db).unwrap(),
        Config::default(),
        spext_sync_server::service::system_clock(),
    ));
    let net = Arc::new(InProc::new(svc));
    let k = SyncKey::generate();
    let d = k.derive();
    let api = Api::new(
        "http://test",
        net,
        &d.space_hex(),
        &d.auth_token(),
        &"ab".repeat(16),
    );
    api.register(b"d").unwrap();
    let marker = b"CIPHERTEXT-MARKER-7f3a9c";
    let mut blob = vec![1u8];
    for _ in 0..200 {
        blob.extend_from_slice(marker);
    }
    let ver = spext_sync::hlc::from_ms(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis() as i64,
    );
    api.push(vec![PushRecord {
        rid: "cd".repeat(16),
        ver,
        deleted: false,
        blob: spext_sync::transport::b64(&blob),
    }])
    .unwrap();
    let on_disk = |needle: &[u8]| -> bool {
        std::fs::read_dir(dir.path()).unwrap().any(|f| {
            let bytes = std::fs::read(f.unwrap().path()).unwrap_or_default();
            bytes.windows(needle.len()).any(|w| w == needle)
        })
    };
    assert!(
        on_disk(marker),
        "the marker should be on disk before closing"
    );
    api.delete_space().unwrap();
    // secure_delete 把空闲页清零，关空间后再做一次 checkpoint 把 WAL 截断：库文件和 WAL 里都找不到密文
    assert!(
        !on_disk(marker),
        "ciphertext still on disk after closing the space"
    );
}
