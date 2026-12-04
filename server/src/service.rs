//! 请求处理：路由、认证、限流、配额。和 HTTP 库无关（[`Request`] → [`Response`]），测试里可以直接调。

use crate::limiter::Limiter;
use crate::store::{PutResult, Store};
use base64::Engine as _;
use serde::Serialize;
use sha2::{Digest, Sha256};
use spext_sync::protocol::{self, code, status, *};
use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Arc, Mutex};
use subtle::ConstantTimeEq;

#[derive(Debug, Clone)]
pub struct Request {
    pub method: String,
    /// 路径（不含查询串）
    pub path: String,
    pub query: String,
    /// 头名一律小写
    pub headers: HashMap<String, String>,
    pub body: Vec<u8>,
    pub ip: IpAddr,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Response {
    pub status: u16,
    pub retry_after: Option<u64>,
    pub body: Vec<u8>,
}

impl Response {
    fn json<T: Serialize>(status: u16, v: &T) -> Self {
        Self {
            status,
            retry_after: None,
            body: serde_json::to_vec(v).unwrap_or_default(),
        }
    }

    fn error(status: u16, code: &str, message: &str) -> Self {
        Self::json(
            status,
            &ErrorBody {
                error: code.into(),
                message: message.into(),
            },
        )
    }

    pub fn code(&self) -> Option<String> {
        serde_json::from_slice::<ErrorBody>(&self.body)
            .ok()
            .map(|b| b.error)
    }
}

#[derive(Debug, Clone)]
pub struct Config {
    pub limits: Limits,
    /// 最多多少个同步空间（不含已关闭的）
    pub max_spaces: u64,
    /// 设了就要求新建同步空间时带这个邀请码
    pub invite: Option<String>,
    /// 每个 IP 十分钟内最多认证失败几次。超过以后到窗口结束前，这个 IP **又失败的**请求回 429；
    /// 凭证对的请求照常放行（同一个出口 IP 后面的其他人不受影响）
    pub auth_failures_per_ip: u32,
    /// 每个 IP 每小时最多新建几个同步空间
    pub spaces_per_ip_per_hour: u32,
    /// 最多留多少个已关闭的空间（那一行：id 和凭证哈希，让拿旧密钥的设备收到 410）。满了删最早关闭的
    pub max_closed_spaces: u64,
    /// 设备信息密文的上限（字节）
    pub max_device_info: usize,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            limits: Limits {
                max_body_bytes: 4 << 20,
                max_record_bytes: 256 << 10,
                max_push_records: 500,
                max_pull_records: 1000,
                max_devices: 32,
                quota_bytes: 512 << 20,
                quota_records: 2_000_000,
                rate_per_minute: 600,
            },
            max_spaces: 1000,
            invite: None,
            auth_failures_per_ip: 30,
            spaces_per_ip_per_hour: 10,
            max_closed_spaces: 10_000,
            max_device_info: 4096,
        }
    }
}

pub type Clock = Arc<dyn Fn() -> i64 + Send + Sync>;

pub fn system_clock() -> Clock {
    Arc::new(|| {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0)
    })
}

pub struct Service {
    pub config: Config,
    store: Mutex<Store>,
    limiter: Limiter,
    clock: Clock,
}

type Res<T> = std::result::Result<T, Response>;

fn db_err(e: rusqlite::Error) -> Response {
    eprintln!("database error: {e}");
    Response::error(500, code::SERVER_ERROR, "database error")
}

fn bad(msg: &str) -> Response {
    Response::error(400, code::BAD_REQUEST, msg)
}

fn hash_token(token: &[u8]) -> Vec<u8> {
    Sha256::digest(token).to_vec()
}

fn query_param<'a>(query: &'a str, name: &str) -> Option<&'a str> {
    query
        .split('&')
        .filter_map(|p| p.split_once('='))
        .find(|(k, _)| *k == name)
        .map(|(_, v)| v)
}

impl Service {
    pub fn new(store: Store, config: Config, clock: Clock) -> Self {
        Self {
            config,
            store: Mutex::new(store),
            limiter: Limiter::default(),
            clock,
        }
    }

    fn now(&self) -> i64 {
        (self.clock)()
    }

    pub fn info(&self) -> Info {
        Info {
            protocols: vec![PROTOCOL_VERSION],
            server: concat!("spext-sync-server/", env!("CARGO_PKG_VERSION")).into(),
            limits: self.config.limits.clone(),
            invite_required: self.config.invite.is_some(),
        }
    }

    pub fn handle(&self, req: &Request) -> Response {
        let now = self.now();
        let segs: Vec<&str> = req.path.trim_matches('/').split('/').collect();
        let m = req.method.as_str();
        match segs.as_slice() {
            ["healthz"] => Response {
                status: 200,
                retry_after: None,
                body: b"{\"ok\":true}".to_vec(),
            },
            ["v1", "info"] if m == "GET" => Response::json(200, &self.info()),
            ["v1", "info"] => Response::error(405, code::METHOD_NOT_ALLOWED, ""),
            ["v1", "spaces", space, rest @ ..] => {
                if !protocol::is_id(space) {
                    return Response::error(404, code::NOT_FOUND, "bad space id");
                }
                match self.space_request(req, space, rest, now) {
                    Ok(r) | Err(r) => r,
                }
            }
            _ => Response::error(404, code::NOT_FOUND, "no such endpoint"),
        }
    }

    fn token(&self, req: &Request) -> Option<Vec<u8>> {
        let h = req.headers.get("authorization")?;
        let t = h.strip_prefix("Bearer ")?.trim();
        let raw = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .decode(t)
            .ok()?;
        (raw.len() == 32).then_some(raw)
    }

    fn unauthorized(&self, req: &Request, now: i64) -> Response {
        self.failed(
            req,
            now,
            Response::error(401, code::UNAUTHORIZED, "bad credentials"),
        )
    }

    /// 认证失败（凭证、邀请码）：记一次；这个 IP 失败太多了就回 429 代替。
    /// 只罚失败的请求：同一个出口 IP 后面有人乱试，别人凭证对的请求照常通过。
    fn failed(&self, req: &Request, now: i64, resp: Response) -> Response {
        if let Some(wait) = self
            .limiter
            .auth_blocked(req.ip, now, self.config.auth_failures_per_ip)
        {
            let mut r = Response::error(429, code::RATE_LIMITED, "too many failed attempts");
            r.retry_after = Some(wait);
            return r;
        }
        self.limiter.auth_failed(req.ip, now);
        resp
    }

    fn space_request(&self, req: &Request, space: &str, rest: &[&str], now: i64) -> Res<Response> {
        let m = req.method.as_str();
        let route = match (m, rest) {
            ("GET", []) => Route::Status,
            ("DELETE", []) => Route::Close,
            ("PUT", ["devices", d]) => Route::Register(d),
            ("GET", ["devices"]) => Route::Devices,
            ("DELETE", ["devices", d]) => Route::Revoke(d),
            ("POST", ["push"]) => Route::Push,
            ("GET", ["pull"]) => Route::Pull,
            (_, [] | ["devices"] | ["devices", _] | ["push"] | ["pull"]) => {
                return Err(Response::error(405, code::METHOD_NOT_ALLOWED, ""))
            }
            _ => return Err(Response::error(404, code::NOT_FOUND, "no such endpoint")),
        };
        let Some(token) = self.token(req) else {
            return Err(self.unauthorized(req, now));
        };
        let token_hash = hash_token(&token);
        let mut store = self
            .store
            .lock()
            .map_err(|_| Response::error(500, code::SERVER_ERROR, "lock poisoned"))?;
        let existing = Store::space(&store.conn, space).map_err(db_err)?;
        match &existing {
            Some(s) => {
                // 常数时间比较凭证的哈希
                if !bool::from(s.auth_hash.as_slice().ct_eq(&token_hash)) {
                    return Err(self.unauthorized(req, now));
                }
                if s.closed {
                    return Err(Response::error(
                        410,
                        code::SPACE_CLOSED,
                        "this sync space was closed",
                    ));
                }
            }
            None => {
                // 只有注册设备能新建同步空间；别的请求对不存在的空间一律当凭证错
                if !matches!(route, Route::Register(_)) {
                    return Err(self.unauthorized(req, now));
                }
            }
        }
        if let Some(wait) =
            self.limiter
                .space_request(space, now, self.config.limits.rate_per_minute)
        {
            let mut r = Response::error(429, code::RATE_LIMITED, "too many requests");
            r.retry_after = Some(wait);
            return Err(r);
        }
        let conn = &mut store.conn;
        if let Route::Register(device) = route {
            return self.register(
                conn,
                req,
                space,
                device,
                existing.is_none(),
                &token_hash,
                now,
            );
        }
        // 其余请求要求设备已注册、没被撤销
        let device = req
            .headers
            .get(&HEADER_DEVICE.to_ascii_lowercase())
            .map(String::as_str)
            .unwrap_or("");
        if !protocol::is_id(device) {
            return Err(bad("missing or malformed device id"));
        }
        match Store::device(conn, space, device).map_err(db_err)? {
            None => {
                return Err(Response::error(
                    403,
                    code::DEVICE_UNKNOWN,
                    "device is not registered",
                ))
            }
            Some(d) if d.revoked => {
                return Err(Response::error(
                    403,
                    code::DEVICE_REVOKED,
                    "device was revoked",
                ))
            }
            Some(_) => Store::touch_device(conn, space, device, now).map_err(db_err)?,
        }
        match route {
            Route::Status => {
                let s = Store::space(conn, space)
                    .map_err(db_err)?
                    .ok_or_else(|| db_err(rusqlite::Error::QueryReturnedNoRows))?;
                let devices = Store::devices(conn, space).map_err(db_err)?;
                Ok(Response::json(
                    200,
                    &SpaceStatus {
                        head: s.head,
                        records: s.records,
                        tombstones: s.tombstones,
                        bytes: s.bytes,
                        devices: devices.len() as u32,
                        quota_bytes: self.config.limits.quota_bytes,
                        quota_records: self.config.limits.quota_records,
                        server_time: now,
                    },
                ))
            }
            Route::Close => {
                let tx = conn.transaction().map_err(db_err)?;
                Store::close_space(&tx, space, now).map_err(db_err)?;
                tx.commit().map_err(db_err)?;
                // 被删掉的密文不在 WAL 里留着（secure_delete 已经把主库里的空闲页清零）
                if let Err(e) = Store::checkpoint(conn) {
                    eprintln!("checkpoint after closing a space failed: {e}");
                }
                Ok(Response::json(200, &serde_json::json!({ "closed": true })))
            }
            Route::Devices => self.devices_response(conn, space, now),
            Route::Revoke(target) => {
                if !protocol::is_id(target) {
                    // 路径里的 id 格式不对：404（协议 §5）
                    return Err(Response::error(404, code::NOT_FOUND, "no such device"));
                }
                if !Store::revoke_device(conn, space, target).map_err(db_err)? {
                    return Err(Response::error(404, code::NOT_FOUND, "no such device"));
                }
                self.devices_response(conn, space, now)
            }
            Route::Push => self.push(conn, req, space, device, now),
            Route::Pull => self.pull(conn, req, space, now),
            Route::Register(_) => unreachable!("handled above"),
        }
    }

    fn devices_response(
        &self,
        conn: &rusqlite::Connection,
        space: &str,
        now: i64,
    ) -> Res<Response> {
        let s = Store::space(conn, space).map_err(db_err)?;
        let devices = Store::devices(conn, space).map_err(db_err)?;
        let b64 = base64::engine::general_purpose::STANDARD;
        Ok(Response::json(
            200,
            &DevicesResponse {
                devices: devices
                    .into_iter()
                    .map(|d| DeviceEntry {
                        id: d.id,
                        info: b64.encode(&d.info),
                        created_at: d.created_at,
                        last_seen: d.last_seen,
                        revoked: d.revoked,
                    })
                    .collect(),
                head: s.map_or(0, |s| s.head),
                server_time: now,
            },
        ))
    }

    #[allow(clippy::too_many_arguments)]
    fn register(
        &self,
        conn: &mut rusqlite::Connection,
        req: &Request,
        space: &str,
        device: &str,
        create: bool,
        token_hash: &[u8],
        now: i64,
    ) -> Res<Response> {
        if !protocol::is_id(device) {
            // 路径里的 id 格式不对：404（协议 §5）
            return Err(Response::error(404, code::NOT_FOUND, "no such device"));
        }
        let body: RegisterRequest =
            serde_json::from_slice(&req.body).map_err(|_| bad("malformed body"))?;
        let info = base64::engine::general_purpose::STANDARD
            .decode(&body.info)
            .map_err(|_| bad("device info is not base64"))?;
        if info.len() > self.config.max_device_info {
            return Err(Response::error(
                413,
                code::PAYLOAD_TOO_LARGE,
                "device info too large",
            ));
        }
        let tx = conn.transaction().map_err(db_err)?;
        if create {
            if let Some(invite) = &self.config.invite {
                let given = req.headers.get(&HEADER_INVITE.to_ascii_lowercase());
                let ok = given.is_some_and(|g| {
                    bool::from(
                        Sha256::digest(g.as_bytes()).ct_eq(&Sha256::digest(invite.as_bytes())),
                    )
                });
                if !ok {
                    return Err(self.failed(
                        req,
                        now,
                        Response::error(
                            403,
                            code::INVITE_REQUIRED,
                            "an invite code is required to create a sync space",
                        ),
                    ));
                }
            }
            if Store::count_open_spaces(&tx).map_err(db_err)? >= self.config.max_spaces {
                return Err(Response::error(
                    507,
                    code::TOO_MANY_SPACES,
                    "this server is full",
                ));
            }
            if let Some(wait) =
                self.limiter
                    .space_created(req.ip, now, self.config.spaces_per_ip_per_hour)
            {
                let mut r = Response::error(429, code::RATE_LIMITED, "too many new sync spaces");
                r.retry_after = Some(wait);
                return Err(r);
            }
            // 建了又关、关了又建：关闭的空间那一行也有上限，满了删掉最早关闭的
            if Store::count_closed_spaces(&tx).map_err(db_err)? >= self.config.max_closed_spaces {
                let n = Store::purge_closed(&tx, self.config.max_closed_spaces.saturating_sub(1))
                    .map_err(db_err)?;
                eprintln!(
                    "purged {n} closed sync spaces (limit {})",
                    self.config.max_closed_spaces
                );
            }
            Store::create_space(&tx, space, token_hash, now).map_err(db_err)?;
        }
        match Store::device(&tx, space, device).map_err(db_err)? {
            Some(d) if d.revoked => {
                return Err(Response::error(
                    403,
                    code::DEVICE_REVOKED,
                    "device was revoked",
                ))
            }
            Some(_) => {}
            None => {
                // 上限只算没撤销的设备；撤销的那一行留着（不然它能重新注册），另外总数（含撤销）不超过上限的 4 倍
                let (active, total) = Store::device_counts(&tx, space).map_err(db_err)?;
                let max = self.config.limits.max_devices;
                if active >= max || total >= max.saturating_mul(4) {
                    return Err(Response::error(
                        403,
                        code::TOO_MANY_DEVICES,
                        "too many devices in this sync space",
                    ));
                }
            }
        }
        Store::upsert_device(&tx, space, device, &info, now).map_err(db_err)?;
        tx.commit().map_err(db_err)?;
        self.devices_response(conn, space, now)
    }

    fn push(
        &self,
        conn: &mut rusqlite::Connection,
        req: &Request,
        space: &str,
        device: &str,
        now: i64,
    ) -> Res<Response> {
        let body: PushRequest =
            serde_json::from_slice(&req.body).map_err(|_| bad("malformed body"))?;
        let l = &self.config.limits;
        if body.records.len() > l.max_push_records as usize {
            return Err(Response::error(
                413,
                code::PAYLOAD_TOO_LARGE,
                "too many records in one push",
            ));
        }
        let b64 = base64::engine::general_purpose::STANDARD;
        let mut decoded = Vec::with_capacity(body.records.len());
        for r in &body.records {
            if !protocol::is_id(&r.rid) {
                return Err(bad("malformed rid"));
            }
            if r.ver == 0 || r.ver > i64::MAX as u64 {
                return Err(bad("ver out of range"));
            }
            // 版本号的毫秒部分不能超前服务器时间一天以上（协议 §4）：时钟拨到很远未来的设备不能把整个空间的版本号拖过去
            if spext_sync::hlc::too_far_ahead(r.ver, now) {
                return Err(Response::error(
                    400,
                    code::CLOCK_AHEAD,
                    "ver is too far ahead of the server time; check the device clock",
                ));
            }
            let blob = b64.decode(&r.blob).map_err(|_| bad("blob is not base64"))?;
            if blob.is_empty() {
                return Err(bad("empty blob"));
            }
            if blob.len() as u64 > l.max_record_bytes {
                return Err(Response::error(
                    413,
                    code::PAYLOAD_TOO_LARGE,
                    "record too large",
                ));
            }
            decoded.push(blob);
        }
        let tx = conn.transaction().map_err(db_err)?;
        let (mut dbytes, mut drecords, mut dtomb) = (0i64, 0i64, 0i64);
        let mut results = Vec::with_capacity(body.records.len());
        for (r, blob) in body.records.iter().zip(&decoded) {
            let (res, b, n, t) =
                Store::put(&tx, space, &r.rid, r.ver, device, r.deleted, blob).map_err(db_err)?;
            dbytes += b;
            drecords += n;
            dtomb += t;
            let (st, seq) = match res {
                PutResult::Stored(s) => (status::STORED, s),
                PutResult::Duplicate(s) => (status::DUPLICATE, s),
                PutResult::Stale(s) => (status::STALE, s),
            };
            results.push(PushResult {
                rid: r.rid.clone(),
                status: st.into(),
                seq,
            });
        }
        let s = Store::space(&tx, space)
            .map_err(db_err)?
            .ok_or_else(|| db_err(rusqlite::Error::QueryReturnedNoRows))?;
        // s 已经含了这次的序号，但用量还没加
        let bytes_after = s.bytes as i64 + dbytes;
        let records_after = s.records as i64 + drecords;
        if dbytes > 0 && bytes_after as u64 > l.quota_bytes
            || drecords > 0 && records_after as u64 > l.quota_records
        {
            // 整批不存（事务回滚）
            drop(tx);
            return Err(Response::error(
                507,
                code::QUOTA_EXCEEDED,
                "storage quota exceeded",
            ));
        }
        Store::add_usage(&tx, space, dbytes, drecords, dtomb).map_err(db_err)?;
        let head = s.head;
        tx.commit().map_err(db_err)?;
        Ok(Response::json(
            200,
            &PushResponse {
                results,
                head,
                server_time: now,
            },
        ))
    }

    fn pull(
        &self,
        conn: &rusqlite::Connection,
        req: &Request,
        space: &str,
        now: i64,
    ) -> Res<Response> {
        let after = match query_param(&req.query, "after") {
            None => 0,
            Some(v) => v
                .parse::<u64>()
                .map_err(|_| bad("after must be a number"))?,
        };
        let max = self.config.limits.max_pull_records;
        let limit = match query_param(&req.query, "limit") {
            None => max,
            Some(v) => v
                .parse::<u32>()
                .map_err(|_| bad("limit must be a number"))?
                .clamp(1, max),
        };
        // 同一个连接、加锁，记录和 head 是同一时刻的
        let s = Store::space(conn, space)
            .map_err(db_err)?
            .ok_or_else(|| db_err(rusqlite::Error::QueryReturnedNoRows))?;
        let (rows, more) = Store::pull(conn, space, after, limit).map_err(db_err)?;
        let b64 = base64::engine::general_purpose::STANDARD;
        Ok(Response::json(
            200,
            &PullResponse {
                records: rows
                    .into_iter()
                    .map(|r| PulledRecord {
                        seq: r.seq,
                        rid: r.rid,
                        ver: r.ver,
                        device: r.device,
                        deleted: r.deleted,
                        blob: b64.encode(&r.blob),
                    })
                    .collect(),
                head: s.head,
                more,
                server_time: now,
            },
        ))
    }
}

enum Route<'a> {
    Status,
    Close,
    Register(&'a str),
    Devices,
    Revoke(&'a str),
    Push,
    Pull,
}
