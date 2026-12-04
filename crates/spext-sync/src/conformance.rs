//! 服务端一致性测试：只用协议（docs/sync-protocol.md），对任何服务端实现都能跑
//! （参考服务端、以后的 Cloudflare Workers 版本）。每项检查用新的随机同步空间，互不影响，可以对着
//! 一个在用的服务端跑（会留下几个小的、已关闭的空间）。
//!
//! 跑法：`SPEXT_SYNC_TEST_SERVER=https://sync.example.com cargo test --test conformance -- --nocapture`
//! （服务端要邀请码时再设 `SPEXT_SYNC_TEST_INVITE`）。

use crate::key::{hex, SyncKey};
use crate::protocol::{code, status, *};
use crate::transport::{b64, Api, ApiError, RawClient, RawRequest};
use std::sync::Arc;

/// 一项检查的结果。
#[derive(Debug)]
pub struct Check {
    pub name: &'static str,
    pub result: Result<(), String>,
}

struct Ctx {
    base: String,
    raw: Arc<dyn RawClient>,
    invite: Option<String>,
}

struct Space {
    api: Api,
    space: String,
    auth: String,
}

fn random_hex() -> String {
    let mut b = [0u8; 16];
    getrandom::getrandom(&mut b).expect("random");
    hex(&b)
}

fn ensure(cond: bool, msg: impl Into<String>) -> Result<(), String> {
    if cond {
        Ok(())
    } else {
        Err(msg.into())
    }
}

fn expect_code<T: std::fmt::Debug>(
    r: Result<T, ApiError>,
    status: u16,
    code: &str,
) -> Result<(), String> {
    match r {
        Err(ApiError::Status {
            status: s, code: c, ..
        }) if s == status && c == code => Ok(()),
        other => Err(format!("expected {status} {code}, got {other:?}")),
    }
}

fn rec(rid: &str, ver: u64, deleted: bool, blob: &[u8]) -> PushRecord {
    PushRecord {
        rid: rid.into(),
        ver,
        deleted,
        blob: b64(blob),
    }
}

impl Ctx {
    fn space(&self) -> Result<Space, String> {
        let d = SyncKey::generate().derive();
        let space = d.space_hex();
        let auth = d.auth_token();
        let api = self.api(&space, &auth, &random_hex());
        api.register(b"device-info")
            .map_err(|e| format!("register: {e}"))?;
        Ok(Space { api, space, auth })
    }

    fn api(&self, space: &str, auth: &str, device: &str) -> Api {
        Api::new(&self.base, self.raw.clone(), space, auth, device).with_invite(self.invite.clone())
    }

    /// 同一个空间的另一台设备（已注册）。
    fn second_device(&self, s: &Space) -> Result<Api, String> {
        let api = self.api(&s.space, &s.auth, &random_hex());
        api.register(b"second")
            .map_err(|e| format!("register: {e}"))?;
        Ok(api)
    }

    fn raw(
        &self,
        s: &Space,
        method: &'static str,
        rest: &str,
        body: Option<Vec<u8>>,
        device: &str,
    ) -> RawRequest {
        RawRequest {
            method,
            path: format!("{API_PREFIX}/spaces/{}{rest}", s.space),
            headers: vec![
                ("Authorization".into(), format!("Bearer {}", s.auth)),
                (HEADER_DEVICE.into(), device.into()),
            ],
            body,
        }
    }
}

fn check(name: &'static str, f: impl FnOnce() -> Result<(), String>) -> Check {
    Check { name, result: f() }
}

/// 跑全部检查。
pub fn run(base: &str, raw: Arc<dyn RawClient>, invite: Option<&str>) -> Vec<Check> {
    let c = Ctx {
        base: base.trim_end_matches('/').to_string(),
        raw,
        invite: invite.map(str::to_string),
    };
    let info = c.api(&random_hex(), "x", &random_hex()).info();
    let limits = match &info {
        Ok(i) => i.limits.clone(),
        Err(e) => {
            return vec![Check {
                name: "info",
                result: Err(format!("GET /v1/info failed: {e}")),
            }]
        }
    };
    let mut out = vec![check("info", || {
        let i = info.as_ref().map_err(|e| e.to_string())?;
        ensure(
            i.protocols.contains(&PROTOCOL_VERSION),
            "protocol 1 not listed",
        )?;
        ensure(i.limits.max_push_records >= 100, "max_push_records < 100")?;
        ensure(i.limits.max_pull_records >= 100, "max_pull_records < 100")?;
        ensure(
            i.limits.max_record_bytes >= 64 * 1024,
            "max_record_bytes < 64 KiB",
        )?;
        ensure(i.limits.max_body_bytes >= 1 << 20, "max_body_bytes < 1 MiB")
    })];

    out.push(check("unknown_route_is_404", || {
        let api = c.api(&random_hex(), "x", &random_hex());
        let r: Result<serde_json::Value, _> = api.call(RawRequest {
            method: "GET",
            path: "/v1/nope".into(),
            headers: vec![],
            body: None,
        });
        expect_code(r, 404, code::NOT_FOUND)
    }));

    out.push(check("register_creates_space_and_is_idempotent", || {
        let s = c.space()?;
        let again = s
            .api
            .register(b"device-info-2")
            .map_err(|e| e.to_string())?;
        ensure(
            again.devices.len() == 1,
            format!("devices: {}", again.devices.len()),
        )?;
        ensure(again.devices[0].id == s.api.device(), "device id")?;
        ensure(!again.devices[0].revoked, "revoked")?;
        let list = s.api.devices().map_err(|e| e.to_string())?;
        ensure(list.devices.len() == 1, "list")?;
        let st = s.api.status().map_err(|e| e.to_string())?;
        ensure(
            st.head == 0 && st.records == 0 && st.devices == 1,
            format!("{st:?}"),
        )
    }));

    out.push(check("bad_credentials_are_401", || {
        let s = c.space()?;
        let wrong = SyncKey::generate().derive().auth_token();
        let api = c.api(&s.space, &wrong, s.api.device());
        expect_code(api.pull(0, 10), 401, code::UNAUTHORIZED)?;
        expect_code(api.register(b"x"), 401, code::UNAUTHORIZED)?;
        // 没有 Authorization
        let r: Result<serde_json::Value, _> = s.api.call(RawRequest {
            method: "GET",
            path: format!("{API_PREFIX}/spaces/{}/pull", s.space),
            headers: vec![(HEADER_DEVICE.into(), s.api.device().into())],
            body: None,
        });
        expect_code(r, 401, code::UNAUTHORIZED)?;
        // 不存在的空间
        let ghost = SyncKey::generate().derive();
        let api = c.api(&ghost.space_hex(), &ghost.auth_token(), &random_hex());
        expect_code(api.pull(0, 10), 401, code::UNAUTHORIZED)
    }));

    out.push(check("credentials_do_not_cross_spaces", || {
        let a = c.space()?;
        let b = c.space()?;
        a.api
            .push(vec![rec(&random_hex(), 1, false, b"secret-of-a")])
            .map_err(|e| e.to_string())?;
        // 用 b 的凭证访问 a 的空间
        let cross = c.api(&a.space, &b.auth, b.api.device());
        expect_code(cross.pull(0, 10), 401, code::UNAUTHORIZED)?;
        expect_code(
            cross.push(vec![rec(&random_hex(), 1, false, b"x")]),
            401,
            code::UNAUTHORIZED,
        )?;
        let pb = b.api.pull(0, 10).map_err(|e| e.to_string())?;
        ensure(pb.records.is_empty() && pb.head == 0, "b sees a's records")
    }));

    out.push(check("unregistered_device_is_403", || {
        let s = c.space()?;
        let stranger = c.api(&s.space, &s.auth, &random_hex());
        expect_code(stranger.pull(0, 10), 403, code::DEVICE_UNKNOWN)?;
        expect_code(
            stranger.push(vec![rec(&random_hex(), 1, false, b"x")]),
            403,
            code::DEVICE_UNKNOWN,
        )
    }));

    out.push(check("push_and_pull_round_trip", || {
        let s = c.space()?;
        let other = c.second_device(&s)?;
        // 超过 2^53 的版本号必须原样保留（JSON 里是字符串）。现在的 HLC 本来就超过 2^53，
        // 用服务器时间算，免得撞上「不能超前服务器时间一天」的上界
        let now = s.api.devices().map_err(|e| e.to_string())?.server_time;
        let big = crate::hlc::from_ms(now) + 12345;
        ensure(
            big > 1 << 53,
            "server_time is not a plausible millisecond timestamp",
        )?;
        let r1 = random_hex();
        let r2 = random_hex();
        let resp = s
            .api
            .push(vec![
                rec(&r1, big, false, b"one"),
                rec(&r2, 7, false, b"two"),
            ])
            .map_err(|e| e.to_string())?;
        ensure(resp.results.len() == 2, "results")?;
        ensure(
            resp.results.iter().all(|r| r.status == status::STORED),
            format!("{:?}", resp.results),
        )?;
        ensure(
            resp.results[0].rid == r1 && resp.results[1].rid == r2,
            "result order",
        )?;
        ensure(resp.results[0].seq < resp.results[1].seq, "seq increases")?;
        ensure(resp.head == resp.results[1].seq, "head")?;
        let p = other.pull(0, 100).map_err(|e| e.to_string())?;
        ensure(p.records.len() == 2 && !p.more, "pull count")?;
        ensure(p.records[0].ver == big, format!("ver {}", p.records[0].ver))?;
        ensure(p.records[0].device == s.api.device(), "device")?;
        ensure(p.records[0].blob == b64(b"one"), "blob")?;
        ensure(p.head == resp.head, "head")?;
        let after = other
            .pull(p.records[0].seq, 100)
            .map_err(|e| e.to_string())?;
        ensure(
            after.records.len() == 1 && after.records[0].rid == r2,
            "after",
        )
    }));

    out.push(check("far_future_versions_are_refused", || {
        let s = c.space()?;
        let now = s.api.devices().map_err(|e| e.to_string())?.server_time;
        let ahead = |ms: i64| crate::hlc::from_ms(now + ms);
        // 一天以上：整批拒收（400 clock_ahead），什么都不存
        expect_code(
            s.api.push(vec![
                rec(&random_hex(), ahead(3_600_000), false, b"ok"),
                rec(
                    &random_hex(),
                    ahead(2 * crate::hlc::MAX_FUTURE_MS),
                    false,
                    b"far",
                ),
            ]),
            400,
            code::CLOCK_AHEAD,
        )?;
        // 2^63−1 也是一样（以前只检查不超过 2^63−1）
        expect_code(
            s.api
                .push(vec![rec(&random_hex(), i64::MAX as u64, false, b"max")]),
            400,
            code::CLOCK_AHEAD,
        )?;
        let st = s.api.status().map_err(|e| e.to_string())?;
        ensure(st.head == 0, "nothing stored")?;
        // 快一个小时的可以（设备之间时钟有偏差是正常的）
        let r = s
            .api
            .push(vec![rec(&random_hex(), ahead(3_600_000), false, b"ok")])
            .map_err(|e| e.to_string())?;
        ensure(
            r.results[0].status == status::STORED,
            format!("{:?}", r.results),
        )
    }));

    out.push(check("malformed_path_ids_are_404", || {
        let s = c.space()?;
        let dev = s.api.device().to_string();
        for (method, rest, body) in [
            (
                "PUT",
                "/devices/NOT-AN-ID".to_string(),
                Some(br#"{"info":"eA=="}"#.to_vec()),
            ),
            (
                "PUT",
                format!("/devices/{}", random_hex().to_uppercase()),
                Some(br#"{"info":"eA=="}"#.to_vec()),
            ),
            ("DELETE", "/devices/xyz".to_string(), None),
        ] {
            let r: Result<serde_json::Value, _> = s.api.call(c.raw(&s, method, &rest, body, &dev));
            expect_code(r, 404, code::NOT_FOUND).map_err(|e| format!("{method} {rest}: {e}"))?;
        }
        let r: Result<serde_json::Value, _> = s.api.call(RawRequest {
            method: "GET",
            path: format!("{API_PREFIX}/spaces/{}/pull", s.space.to_uppercase()),
            headers: vec![
                ("Authorization".into(), format!("Bearer {}", s.auth)),
                (HEADER_DEVICE.into(), dev.clone()),
            ],
            body: None,
        });
        expect_code(r, 404, code::NOT_FOUND).map_err(|e| format!("space id: {e}"))
    }));

    out.push(check("duplicate_and_stale_pushes", || {
        let s = c.space()?;
        let rid = random_hex();
        let first = s
            .api
            .push(vec![rec(&rid, 10, false, b"v10")])
            .map_err(|e| e.to_string())?;
        let seq = first.results[0].seq;
        let dup = s
            .api
            .push(vec![rec(&rid, 10, false, b"v10")])
            .map_err(|e| e.to_string())?;
        ensure(
            dup.results[0].status == status::DUPLICATE,
            format!("{:?}", dup.results),
        )?;
        ensure(
            dup.results[0].seq == seq && dup.head == seq,
            "duplicate must not take a new seq",
        )?;
        let stale = s
            .api
            .push(vec![rec(&rid, 9, false, b"v9")])
            .map_err(|e| e.to_string())?;
        ensure(
            stale.results[0].status == status::STALE,
            format!("{:?}", stale.results),
        )?;
        let p = s.api.pull(0, 10).map_err(|e| e.to_string())?;
        ensure(
            p.records.len() == 1 && p.records[0].ver == 10 && p.records[0].blob == b64(b"v10"),
            "kept the newer one",
        )
    }));

    out.push(check("device_id_breaks_ties", || {
        let s = c.space()?;
        let other = c.second_device(&s)?;
        let (lo, hi) = if s.api.device() < other.device() {
            (&s.api, &other)
        } else {
            (&other, &s.api)
        };
        let rid = random_hex();
        hi.push(vec![rec(&rid, 5, false, b"hi")])
            .map_err(|e| e.to_string())?;
        let r = lo
            .push(vec![rec(&rid, 5, false, b"lo")])
            .map_err(|e| e.to_string())?;
        ensure(
            r.results[0].status == status::STALE,
            "same ver, smaller device id must lose",
        )?;
        let p = lo.pull(0, 10).map_err(|e| e.to_string())?;
        ensure(p.records[0].blob == b64(b"hi"), "winner")
    }));

    out.push(check("update_moves_record_to_a_new_seq", || {
        let s = c.space()?;
        let (a, b) = (random_hex(), random_hex());
        s.api
            .push(vec![rec(&a, 1, false, b"a1"), rec(&b, 1, false, b"b1")])
            .map_err(|e| e.to_string())?;
        let p = s.api.pull(0, 10).map_err(|e| e.to_string())?;
        let cursor = p.records.last().map(|r| r.seq).unwrap_or(0);
        s.api
            .push(vec![rec(&a, 2, false, b"a2")])
            .map_err(|e| e.to_string())?;
        let inc = s.api.pull(cursor, 10).map_err(|e| e.to_string())?;
        ensure(
            inc.records.len() == 1 && inc.records[0].rid == a && inc.records[0].ver == 2,
            "incremental",
        )?;
        let all = s.api.pull(0, 10).map_err(|e| e.to_string())?;
        ensure(all.records.len() == 2, "one row per rid")?;
        ensure(
            all.records[0].rid == b && all.records[1].rid == a,
            "order by seq",
        )
    }));

    out.push(check("pagination", || {
        let s = c.space()?;
        let recs: Vec<PushRecord> = (0..5)
            .map(|i| rec(&random_hex(), i + 1, false, b"x"))
            .collect();
        s.api.push(recs).map_err(|e| e.to_string())?;
        let mut cursor = 0;
        let mut seen = 0;
        let mut pages = 0;
        loop {
            let p = s.api.pull(cursor, 2).map_err(|e| e.to_string())?;
            pages += 1;
            ensure(p.records.len() <= 2, "page size")?;
            seen += p.records.len();
            if let Some(last) = p.records.last() {
                ensure(last.seq > cursor, "seq increases")?;
                cursor = last.seq;
            }
            if !p.more {
                break;
            }
            ensure(pages < 10, "too many pages")?;
        }
        ensure(
            seen == 5 && pages == 3,
            format!("seen {seen} in {pages} pages"),
        )?;
        // limit 超过上限时按上限，不报错
        let p = s.api.pull(0, u32::MAX).map_err(|e| e.to_string())?;
        ensure(p.records.len() == 5, "clamped limit")
    }));

    out.push(check("tombstones", || {
        let s = c.space()?;
        let rid = random_hex();
        s.api
            .push(vec![rec(&rid, 1, false, b"live")])
            .map_err(|e| e.to_string())?;
        s.api
            .push(vec![rec(&rid, 2, true, b"tomb")])
            .map_err(|e| e.to_string())?;
        let p = s.api.pull(0, 10).map_err(|e| e.to_string())?;
        ensure(
            p.records.len() == 1 && p.records[0].deleted && p.records[0].ver == 2,
            "tombstone kept",
        )?;
        let st = s.api.status().map_err(|e| e.to_string())?;
        ensure(st.records == 1 && st.tombstones == 1, format!("{st:?}"))
    }));

    out.push(check("malformed_requests_are_400", || {
        let s = c.space()?;
        let dev = s.api.device().to_string();
        let bodies: Vec<(&str, String)> = vec![
            ("not json", "{".into()),
            ("bad rid", r#"{"records":[{"rid":"xyz","ver":"1","deleted":false,"blob":"eA=="}]}"#.to_string()),
            ("ver 0", format!(r#"{{"records":[{{"rid":"{}","ver":"0","deleted":false,"blob":"eA=="}}]}}"#, random_hex())),
            ("numeric ver", format!(r#"{{"records":[{{"rid":"{}","ver":1,"deleted":false,"blob":"eA=="}}]}}"#, random_hex())),
            ("ver > 2^63-1", format!(r#"{{"records":[{{"rid":"{}","ver":"9223372036854775808","deleted":false,"blob":"eA=="}}]}}"#, random_hex())),
            ("blob not base64", format!(r#"{{"records":[{{"rid":"{}","ver":"1","deleted":false,"blob":"!!"}}]}}"#, random_hex())),
            ("empty blob", format!(r#"{{"records":[{{"rid":"{}","ver":"1","deleted":false,"blob":""}}]}}"#, random_hex())),
        ];
        for (what, body) in bodies {
            let r: Result<serde_json::Value, _> =
                s.api.call(c.raw(&s, "POST", "/push", Some(body.into_bytes()), &dev));
            expect_code(r, 400, code::BAD_REQUEST).map_err(|e| format!("{what}: {e}"))?;
        }
        let r: Result<serde_json::Value, _> = s.api.call(c.raw(&s, "GET", "/pull?after=abc", None, &dev));
        expect_code(r, 400, code::BAD_REQUEST).map_err(|e| format!("after=abc: {e}"))?;
        let r: Result<serde_json::Value, _> = s.api.call(c.raw(&s, "PUT", &format!("/devices/{}", random_hex()), Some(b"{}".to_vec()), &dev));
        expect_code(r, 400, code::BAD_REQUEST).map_err(|e| format!("register without info: {e}"))?;
        let r: Result<serde_json::Value, _> = s.api.call(c.raw(&s, "GET", "/pull", None, "not-an-id"));
        expect_code(r, 400, code::BAD_REQUEST).map_err(|e| format!("bad device header: {e}"))?;
        // 失败的整批不存
        let st = s.api.status().map_err(|e| e.to_string())?;
        ensure(st.head == 0, "nothing stored")
    }));

    out.push(check("size_limits_are_413", || {
        let s = c.space()?;
        let big = vec![7u8; limits.max_record_bytes as usize + 1];
        expect_code(
            s.api.push(vec![rec(&random_hex(), 1, false, &big)]),
            413,
            code::PAYLOAD_TOO_LARGE,
        )
        .map_err(|e| format!("record: {e}"))?;
        let many: Vec<PushRecord> = (0..=limits.max_push_records)
            .map(|i| rec(&random_hex(), i as u64 + 1, false, b"x"))
            .collect();
        expect_code(s.api.push(many), 413, code::PAYLOAD_TOO_LARGE)
            .map_err(|e| format!("count: {e}"))?;
        let huge = vec![b' '; limits.max_body_bytes as usize + 1];
        let r: Result<serde_json::Value, _> =
            s.api
                .call(c.raw(&s, "POST", "/push", Some(huge), s.api.device()));
        // 服务端可能不等请求体发完就回 413 并断开，客户端这边看到的是连接被关
        if !matches!(r, Err(ApiError::Network(_))) {
            expect_code(r, 413, code::PAYLOAD_TOO_LARGE).map_err(|e| format!("body: {e}"))?;
        }
        let st = s.api.status().map_err(|e| e.to_string())?;
        ensure(st.head == 0, "nothing stored")
    }));

    out.push(check("revoked_device_is_locked_out", || {
        let s = c.space()?;
        let other = c.second_device(&s)?;
        let list = s.api.revoke(other.device()).map_err(|e| e.to_string())?;
        ensure(
            list.devices
                .iter()
                .any(|d| d.id == other.device() && d.revoked),
            "listed as revoked",
        )?;
        expect_code(other.pull(0, 10), 403, code::DEVICE_REVOKED)?;
        expect_code(other.register(b"again"), 403, code::DEVICE_REVOKED)?;
        expect_code(s.api.revoke(&random_hex()), 404, code::NOT_FOUND)?;
        s.api.pull(0, 10).map(|_| ()).map_err(|e| e.to_string())
    }));

    out.push(check("closing_a_space_is_permanent", || {
        let s = c.space()?;
        s.api
            .push(vec![rec(&random_hex(), 1, false, b"x")])
            .map_err(|e| e.to_string())?;
        s.api.delete_space().map_err(|e| e.to_string())?;
        expect_code(s.api.pull(0, 10), 410, code::SPACE_CLOSED)?;
        expect_code(s.api.register(b"again"), 410, code::SPACE_CLOSED)?;
        let fresh = c.api(&s.space, &s.auth, &random_hex());
        expect_code(fresh.register(b"new device"), 410, code::SPACE_CLOSED)
    }));

    out
}
