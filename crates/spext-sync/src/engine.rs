//! 同步引擎：注册设备、拉取合并、推送、换密钥、退出。线程模型：一个 [`Engine`] 只在一个线程上用
//! （阻塞的网络请求），应用在自己的后台线程里调 [`Engine::sync`]。说明见 docs/m5.md「给工作包 2 的接口说明」。

use crate::crypto::{self, DeviceInfo, Meta, Plain};
use crate::docs::{self, DocProvider};
use crate::hlc::{self, Clock};
use crate::key::{hex, unhex, Derived, Pairing, SyncKey};
use crate::local::history::HistoryAdapter;
use crate::local::lexicon::LexiconAdapter;
use crate::local::{ApplyEffects, Dirty, Incoming, Loaded, LocalDb, Merge};
use crate::protocol::{self, code, status, Limits, PushRecord, PROTOCOL_VERSION};
use crate::transport::{b64, unb64, Api, ApiError, RawClient};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::Value;
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// 引擎用到的库。`history`、`lexicon` 不给就不同步那部分。
#[derive(Debug, Clone)]
pub struct Paths {
    /// Handy 的 history.db
    pub history: Option<PathBuf>,
    /// spext-core 的 spext.db
    pub lexicon: Option<PathBuf>,
    /// 引擎自己的状态（sync.db：游标、设备 id、待处理的记录）
    pub state: PathBuf,
}

/// 同步账户：服务端 + 同步密钥 + 本设备的名字。密钥由应用存进系统钥匙串，每次启动传进来。
#[derive(Debug, Clone)]
pub struct Account {
    pub server: String,
    pub key: SyncKey,
    /// 服务端要求邀请码时填（只有新建同步空间时用到）
    pub invite: Option<String>,
    pub device_name: String,
    pub platform: String,
}

impl Account {
    pub fn pairing(&self) -> Pairing {
        Pairing {
            server: self.server.clone(),
            key: self.key.clone(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Options {
    /// 一次拉多少条（服务端上限内）
    pub page_size: u32,
    /// 一次推多少条（服务端上限内）
    pub push_batch: usize,
    /// 推送时遇到「服务端有更新的」后，最多再拉推几轮
    pub max_rounds: usize,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            page_size: 500,
            push_batch: 500,
            max_rounds: 3,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SyncError {
    /// 还没设置账户
    NotConfigured,
    /// 凭证不对（密钥错、或者服务端换了数据库）
    Unauthorized,
    /// 本设备被撤销了：应用应该退出同步、提示用户
    Revoked,
    /// 同步空间被关闭了（别的设备换了密钥或清空了）：要重新配对
    SpaceClosed,
    /// 服务端要邀请码才能新建同步空间
    InviteRequired,
    /// 服务端的存储配额满了
    Quota,
    /// 服务端不支持本协议版本
    ProtocolUnsupported(Vec<u32>),
    /// 用户取消
    Cancelled,
    /// 网络或服务端的错误
    Api(ApiError),
    /// 本地库出错
    Db(String),
    /// 应用的数据（模式、提示词）读写出错
    Docs(String),
}

impl SyncError {
    /// 过一会儿自动重试可能就好了。
    pub fn is_transient(&self) -> bool {
        match self {
            SyncError::Api(e) => e.is_transient(),
            SyncError::Db(_) => true,
            _ => false,
        }
    }

    pub fn retry_after(&self) -> Option<u64> {
        match self {
            SyncError::Api(e) => e.retry_after(),
            _ => None,
        }
    }
}

impl std::fmt::Display for SyncError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SyncError::NotConfigured => write!(f, "sync is not set up"),
            SyncError::Unauthorized => write!(f, "the server rejected the sync key"),
            SyncError::Revoked => write!(f, "this device was removed from sync"),
            SyncError::SpaceClosed => write!(f, "the sync space was closed (key rotated or wiped)"),
            SyncError::InviteRequired => write!(f, "the server needs an invite code"),
            SyncError::Quota => write!(f, "the server storage quota is full"),
            SyncError::ProtocolUnsupported(v) => {
                write!(f, "server supports protocol {v:?}, need {PROTOCOL_VERSION}")
            }
            SyncError::Cancelled => write!(f, "cancelled"),
            SyncError::Api(e) => write!(f, "{e}"),
            SyncError::Db(e) => write!(f, "local database error: {e}"),
            SyncError::Docs(e) => write!(f, "settings error: {e}"),
        }
    }
}

impl std::error::Error for SyncError {}

impl From<rusqlite::Error> for SyncError {
    fn from(e: rusqlite::Error) -> Self {
        SyncError::Db(e.to_string())
    }
}

impl From<ApiError> for SyncError {
    fn from(e: ApiError) -> Self {
        match e.code() {
            Some(code::UNAUTHORIZED) => SyncError::Unauthorized,
            Some(code::DEVICE_REVOKED) => SyncError::Revoked,
            Some(code::SPACE_CLOSED) => SyncError::SpaceClosed,
            Some(code::INVITE_REQUIRED) => SyncError::InviteRequired,
            Some(code::QUOTA_EXCEEDED) => SyncError::Quota,
            _ => SyncError::Api(e),
        }
    }
}

pub type Result<T> = std::result::Result<T, SyncError>;

/// 同步进度。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Progress {
    /// 拉取：到了第几号，服务端最大号
    Pulling { cursor: u64, head: u64 },
    /// 推送：推了几条，还剩大约几条
    Pushing { done: u64, remaining: u64 },
}

/// 一次同步的结果。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SyncReport {
    /// 拉到的记录数
    pub pulled: u64,
    /// 合并进本地的（远端更新）
    pub applied: u64,
    /// 本地更新、没动的
    pub kept_local: u64,
    /// 依赖还没到、先放着的
    pub deferred: u64,
    /// 解不开的（被篡改、或者密钥不对）：跳过，不影响其他记录
    pub rejected: u64,
    /// 推上去的
    pub pushed: u64,
    /// 服务端已经有了的（重复推送）
    pub duplicates: u64,
    /// 服务端有更新的
    pub stale: u64,
    /// 单条太大、推不上去的
    pub too_large: u64,
    /// 有远端改动合并进来的集合（应用据此刷新缓存：词库快照、历史页、模式）
    pub changed: BTreeSet<String>,
    /// 被远端删掉的历史条目的录音文件名（应用删掉本机的录音）
    pub removed_files: Vec<String>,
    /// 服务端的数据比本机记得的还旧（服务端从备份恢复了）：本机已把全部数据重新推上去
    pub rewound: bool,
    /// 本机时间减服务端时间（毫秒）
    pub clock_skew_ms: i64,
    pub bytes_up: u64,
    pub bytes_down: u64,
    pub requests: u64,
    /// 同步完时服务端最大序号
    pub head: u64,
}

/// 设备列表里的一台。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceView {
    pub id: String,
    pub name: String,
    pub platform: String,
    pub created_at: i64,
    pub last_seen: i64,
    pub revoked: bool,
    pub this_device: bool,
}

/// 本机同步状态（给设置页显示）。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Status {
    pub configured: bool,
    pub space: String,
    pub device: String,
    pub cursor: u64,
    /// 还没推上去的改动
    pub pending_push: u64,
    /// 依赖还没到的远端记录
    pub pending_pull: u64,
    pub last_sync_ms: Option<i64>,
}

const STATE_SQL: &str = "
CREATE TABLE IF NOT EXISTS state (key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS pending (
    rid TEXT PRIMARY KEY,
    seq INTEGER NOT NULL,
    ver INTEGER NOT NULL,
    dev TEXT NOT NULL,
    coll TEXT NOT NULL,
    key TEXT NOT NULL,
    body TEXT,
    received_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS docs (
    coll TEXT NOT NULL,
    key TEXT NOT NULL,
    hash TEXT NOT NULL,
    ver INTEGER NOT NULL,
    dev TEXT NOT NULL,
    deleted INTEGER NOT NULL DEFAULT 0,
    pushed INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (coll, key)
);
";

/// 一个依赖等了这么久还没到就扔掉（比如它依赖的条目在别的设备上早被删了）。
const PENDING_TTL_MS: i64 = 30 * 24 * 3600 * 1000;

struct Session {
    account: Account,
    keys: Derived,
    api: Api,
    device: [u8; 16],
}

pub struct Engine {
    state: Connection,
    dbs: Vec<LocalDb>,
    docs: Option<Box<dyn DocProvider>>,
    clock: Arc<dyn Clock>,
    raw: Arc<dyn RawClient>,
    session: Option<Session>,
    limits: Option<Limits>,
    pub options: Options,
    cancel: Arc<AtomicBool>,
    progress: Option<Box<dyn FnMut(Progress) + Send>>,
}

fn parse_id(s: &str) -> Option<[u8; 16]> {
    if !protocol::is_id(s) {
        return None;
    }
    let v = unhex(s)?;
    let mut a = [0u8; 16];
    a.copy_from_slice(&v);
    Some(a)
}

fn random_id() -> [u8; 16] {
    let mut b = [0u8; 16];
    getrandom::getrandom(&mut b).expect("system random number generator");
    b
}

impl Engine {
    pub fn open(
        paths: &Paths,
        raw: Arc<dyn RawClient>,
        clock: Arc<dyn Clock>,
        docs: Option<Box<dyn DocProvider>>,
    ) -> Result<Self> {
        let state = Connection::open(&paths.state)?;
        state.busy_timeout(std::time::Duration::from_secs(5))?;
        state.execute_batch(STATE_SQL)?;
        let mut dbs = Vec::new();
        if let Some(p) = &paths.history {
            dbs.push(LocalDb::open(p, Box::new(HistoryAdapter))?);
        }
        if let Some(p) = &paths.lexicon {
            dbs.push(LocalDb::open(p, Box::new(LexiconAdapter))?);
        }
        Ok(Self {
            state,
            dbs,
            docs,
            clock,
            raw,
            session: None,
            limits: None,
            options: Options::default(),
            cancel: Arc::new(AtomicBool::new(false)),
            progress: None,
        })
    }

    /// 别的线程置 true 就会在下一页 / 下一批之间停下（返回 [`SyncError::Cancelled`]），已经完成的部分保留。
    pub fn cancel_flag(&self) -> Arc<AtomicBool> {
        self.cancel.clone()
    }

    pub fn on_progress(&mut self, f: impl FnMut(Progress) + Send + 'static) {
        self.progress = Some(Box::new(f));
    }

    /// 测试用：让触发器用固定的时间。
    pub fn set_fake_db_time(&self, ms: Option<i64>) -> Result<()> {
        for db in &self.dbs {
            db.set_fake_now(ms)?;
        }
        Ok(())
    }

    fn get(&self, key: &str) -> Result<Option<String>> {
        Ok(self
            .state
            .query_row("SELECT value FROM state WHERE key = ?1", [key], |r| {
                r.get(0)
            })
            .optional()?)
    }

    fn put(&self, key: &str, value: &str) -> Result<()> {
        self.state.execute(
            "INSERT INTO state (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    fn get_u64(&self, key: &str) -> Result<u64> {
        Ok(self.get(key)?.and_then(|v| v.parse().ok()).unwrap_or(0))
    }

    fn now(&self) -> i64 {
        self.clock.now_ms()
    }

    pub fn status(&self) -> Result<Status> {
        let mut pending_push = 0;
        for db in &self.dbs {
            pending_push += db.dirty_count()?;
        }
        pending_push +=
            self.state
                .query_row("SELECT COUNT(*) FROM docs WHERE pushed = 0", [], |r| {
                    r.get::<_, i64>(0)
                })? as u64;
        Ok(Status {
            configured: self.session.is_some(),
            space: self.get("space")?.unwrap_or_default(),
            device: self.get("device")?.unwrap_or_default(),
            cursor: self.get_u64("cursor")?,
            pending_push,
            pending_pull: self
                .state
                .query_row("SELECT COUNT(*) FROM pending", [], |r| r.get::<_, i64>(0))?
                as u64,
            last_sync_ms: self.get("last_sync")?.and_then(|v| v.parse().ok()),
        })
    }

    /// 设置账户（应用每次启动、第一次配对、加入时调）。同步空间和上次不同（第一次、换了密钥）时：
    /// 新的设备 id、游标归零、本地数据全部标成要推送。返回同步空间是否变了。
    pub fn set_account(&mut self, account: Account) -> Result<bool> {
        let keys = account.key.derive();
        let space = keys.space_hex();
        let changed = self.get("space")?.as_deref() != Some(space.as_str());
        if changed {
            let dev = hex(&random_id());
            self.state.execute_batch(
                "DELETE FROM pending; UPDATE docs SET pushed = 0;
                 DELETE FROM state WHERE key IN ('cursor', 'registered', 'last_sync');",
            )?;
            self.put("space", &space)?;
            self.put("device", &dev)?;
        }
        let device_hex = self.get("device")?.unwrap_or_default();
        let device = parse_id(&device_hex).ok_or_else(|| SyncError::Db("bad device id".into()))?;
        let now = self.now();
        for db in &mut self.dbs {
            db.device = device_hex.clone();
            db.enable(&space, now, false)?;
        }
        let api = Api::new(
            &account.server,
            self.raw.clone(),
            &space,
            &keys.auth_token(),
            &device_hex,
        )
        .with_invite(account.invite.clone());
        self.session = Some(Session {
            account,
            keys,
            api,
            device,
        });
        Ok(changed)
    }

    pub fn account(&self) -> Option<&Account> {
        self.session.as_ref().map(|s| &s.account)
    }

    fn session(&self) -> Result<&Session> {
        self.session.as_ref().ok_or(SyncError::NotConfigured)
    }

    fn check_cancel(&self) -> Result<()> {
        if self.cancel.swap(false, Ordering::SeqCst) {
            return Err(SyncError::Cancelled);
        }
        Ok(())
    }

    fn emit(&mut self, p: Progress) {
        if let Some(f) = self.progress.as_mut() {
            f(p);
        }
    }

    fn ensure_registered(&mut self) -> Result<()> {
        if self.limits.is_none() {
            let info = self.session()?.api.info()?;
            if !info.protocols.contains(&PROTOCOL_VERSION) {
                return Err(SyncError::ProtocolUnsupported(info.protocols));
            }
            self.limits = Some(info.limits);
        }
        if self.get("registered")?.is_some() {
            return Ok(());
        }
        self.register()
    }

    fn register(&mut self) -> Result<()> {
        let s = self.session()?;
        let blob = crypto::seal_device(
            &s.keys,
            &s.device,
            &DeviceInfo {
                name: s.account.device_name.clone(),
                platform: s.account.platform.clone(),
            },
        );
        s.api.register(&blob)?;
        self.put("registered", "1")
    }

    /// 某个请求遇到「设备未注册」（服务端从备份恢复了、丢了设备表）时重新注册一次再试。
    fn with_device<T>(
        &mut self,
        f: impl Fn(&Api) -> std::result::Result<T, ApiError>,
    ) -> Result<T> {
        match f(&self.session()?.api) {
            Err(e) if e.code() == Some(code::DEVICE_UNKNOWN) => {
                self.register()?;
                Ok(f(&self.session()?.api)?)
            }
            other => Ok(other?),
        }
    }

    /// 同步一次：拉到最新 → 推本地改动 → 有冲突再拉推。可以随时中断（取消、断网、退出），下次接着来。
    pub fn sync(&mut self) -> Result<SyncReport> {
        self.cancel.store(false, Ordering::SeqCst);
        let mut report = SyncReport::default();
        let traffic = self.session()?.api.traffic.clone();
        let (up0, down0, req0) = (
            traffic.up.load(Ordering::Relaxed),
            traffic.down.load(Ordering::Relaxed),
            traffic.requests.load(Ordering::Relaxed),
        );
        let result = (|| -> Result<()> {
            self.ensure_registered()?;
            self.stamp_docs()?;
            for _ in 0..self.options.max_rounds.max(1) {
                self.pull(&mut report)?;
                let stale_before = report.stale;
                self.push(&mut report)?;
                if report.stale == stale_before {
                    break;
                }
            }
            self.retry_pending(&mut report)?;
            Ok(())
        })();
        report.bytes_up = traffic.up.load(Ordering::Relaxed) - up0;
        report.bytes_down = traffic.down.load(Ordering::Relaxed) - down0;
        report.requests = traffic.requests.load(Ordering::Relaxed) - req0;
        result?;
        report.head = self.get_u64("cursor")?;
        self.put("last_sync", &self.now().to_string())?;
        Ok(report)
    }

    /// 只拉取（测试里打乱顺序用；应用用 [`Engine::sync`]）。
    pub fn pull_only(&mut self) -> Result<SyncReport> {
        let mut report = SyncReport::default();
        self.ensure_registered()?;
        self.stamp_docs()?;
        self.pull(&mut report)?;
        self.retry_pending(&mut report)?;
        Ok(report)
    }

    /// 只推送（测试用）。
    pub fn push_only(&mut self) -> Result<SyncReport> {
        let mut report = SyncReport::default();
        self.ensure_registered()?;
        self.stamp_docs()?;
        self.push(&mut report)?;
        Ok(report)
    }

    fn observe(&self, ver: u64) -> Result<()> {
        for db in &self.dbs {
            db.observe(ver)?;
        }
        let cur = self.get_u64("hlc")?;
        if ver > cur {
            self.put("hlc", &ver.to_string())?;
        }
        Ok(())
    }

    fn tick(&self) -> Result<u64> {
        let mut last = self.get_u64("hlc")?;
        for db in &self.dbs {
            last = last.max(db.clock()?);
        }
        let v = hlc::tick(last, self.now());
        self.put("hlc", &v.to_string())?;
        Ok(v)
    }

    // ---------------------------------------------------------------------
    // 拉取
    // ---------------------------------------------------------------------

    fn pull(&mut self, report: &mut SyncReport) -> Result<()> {
        let limit = self
            .options
            .page_size
            .min(self.limits.as_ref().map_or(500, |l| l.max_pull_records))
            .max(1);
        loop {
            self.check_cancel()?;
            let cursor = self.get_u64("cursor")?;
            let resp = self.with_device(|api| api.pull(cursor, limit))?;
            report.clock_skew_ms = self.now() - resp.server_time;
            if resp.head < cursor {
                // 服务端回退了（从备份恢复）：它丢了的东西本机还有，全部重推
                log::warn!(
                    "sync server head {} is behind our cursor {cursor}; re-pushing everything",
                    resp.head
                );
                report.rewound = true;
                self.reenroll()?;
                continue;
            }
            if resp.records.is_empty() {
                break;
            }
            let last = resp.records.last().map(|r| r.seq).unwrap_or(cursor);
            let mut incoming = Vec::with_capacity(resp.records.len());
            for r in &resp.records {
                match self.decode(r.seq, &r.rid, r.ver, &r.device, r.deleted, &r.blob) {
                    Some(x) => incoming.push(x),
                    None => report.rejected += 1,
                }
            }
            report.pulled += resp.records.len() as u64;
            self.merge(incoming, report)?;
            self.put("cursor", &last.max(cursor).to_string())?;
            self.emit(Progress::Pulling {
                cursor: last,
                head: resp.head,
            });
            if !resp.more {
                break;
            }
        }
        Ok(())
    }

    /// 解开一条拉到的记录；解不开（篡改、调包、密钥不对）返回 `None`。
    fn decode(
        &self,
        seq: u64,
        rid: &str,
        ver: u64,
        device: &str,
        deleted: bool,
        blob: &str,
    ) -> Option<(u64, String, Incoming)> {
        let s = self.session.as_ref()?;
        let rid_b = parse_id(rid)?;
        let dev_b = parse_id(device)?;
        let blob = unb64(blob)?;
        let meta = Meta {
            rid: &rid_b,
            ver,
            device: &dev_b,
            deleted,
        };
        match crypto::open(&s.keys, &meta, &blob) {
            Ok(Plain { c, k, d }) => Some((
                seq,
                rid.to_string(),
                Incoming {
                    coll: c,
                    key: k,
                    ver,
                    dev: device.to_string(),
                    body: d,
                },
            )),
            Err(e) => {
                log::warn!("rejected sync record {rid} seq {seq}: {e}");
                None
            }
        }
    }

    fn reenroll(&mut self) -> Result<()> {
        let space = self.get("space")?.unwrap_or_default();
        let now = self.now();
        for db in &mut self.dbs {
            db.enable(&space, now, true)?;
        }
        self.state
            .execute_batch("UPDATE docs SET pushed = 0; DELETE FROM state WHERE key = 'cursor';")?;
        Ok(())
    }

    /// 合并一批（拉到的或待处理的）。`(seq, rid, 记录)`。
    fn merge(
        &mut self,
        items: Vec<(u64, String, Incoming)>,
        report: &mut SyncReport,
    ) -> Result<()> {
        // sync.db 的记账（待处理表）一个事务：逐条自动提交时每条都要落盘一次
        self.state.execute_batch("BEGIN")?;
        let r = self.merge_inner(items, report);
        if r.is_ok() {
            self.state.execute_batch("COMMIT")?;
        } else {
            let _ = self.state.execute_batch("ROLLBACK");
        }
        r
    }

    fn merge_inner(
        &mut self,
        items: Vec<(u64, String, Incoming)>,
        report: &mut SyncReport,
    ) -> Result<()> {
        let mut max_ver = 0;
        let mut per_db: Vec<Vec<(u64, String, Incoming)>> =
            (0..self.dbs.len()).map(|_| vec![]).collect();
        let doc_colls: Vec<&'static str> = self
            .docs
            .as_ref()
            .map(|d| d.collections())
            .unwrap_or_default();
        let mut doc_items = Vec::new();
        for (seq, rid, inc) in items {
            max_ver = max_ver.max(inc.ver);
            if let Some(i) = self.dbs.iter().position(|d| d.handles(&inc.coll)) {
                per_db[i].push((seq, rid, inc));
            } else if doc_colls.contains(&inc.coll.as_str()) {
                doc_items.push((seq, rid, inc));
            } else {
                // 不认识的集合（新版本客户端加的、或本机没接这个库）：留着，以后升级了能用上
                self.save_pending(seq, &rid, &inc)?;
                report.deferred += 1;
            }
        }
        let mut fx = ApplyEffects::default();
        for (i, batch) in per_db.into_iter().enumerate() {
            if batch.is_empty() {
                continue;
            }
            let recs: Vec<Incoming> = batch.iter().map(|(_, _, r)| r.clone()).collect();
            let results = self.dbs[i].merge_batch(&recs, &mut fx)?;
            for ((seq, rid, inc), m) in batch.into_iter().zip(results) {
                self.account_merge(m, seq, &rid, &inc, report)?;
            }
        }
        for (seq, rid, inc) in doc_items {
            let m = self.merge_doc(&inc)?;
            self.account_merge(m, seq, &rid, &inc, report)?;
        }
        report.removed_files.extend(fx.removed_files);
        if max_ver > 0 {
            self.observe(max_ver)?;
        }
        Ok(())
    }

    fn account_merge(
        &mut self,
        m: Merge,
        seq: u64,
        rid: &str,
        inc: &Incoming,
        report: &mut SyncReport,
    ) -> Result<()> {
        match m {
            Merge::Applied => {
                report.applied += 1;
                report.changed.insert(inc.coll.clone());
                self.drop_pending(rid, inc.ver)?;
            }
            Merge::KeptLocal | Merge::Skipped => {
                report.kept_local += 1;
                self.drop_pending(rid, inc.ver)?;
            }
            Merge::Deferred => {
                report.deferred += 1;
                self.save_pending(seq, rid, inc)?;
            }
        }
        Ok(())
    }

    fn save_pending(&self, seq: u64, rid: &str, inc: &Incoming) -> Result<()> {
        self.state.execute(
            "INSERT INTO pending (rid, seq, ver, dev, coll, key, body, received_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(rid) DO UPDATE SET seq = excluded.seq, ver = excluded.ver, dev = excluded.dev,
                body = excluded.body, received_at = excluded.received_at
             WHERE excluded.ver > pending.ver OR (excluded.ver = pending.ver AND excluded.dev >= pending.dev)",
            params![
                rid,
                seq as i64,
                inc.ver as i64,
                inc.dev,
                inc.coll,
                inc.key,
                inc.body.as_ref().map(|b| b.to_string()),
                self.now()
            ],
        )?;
        Ok(())
    }

    fn drop_pending(&self, rid: &str, ver: u64) -> Result<()> {
        self.state.execute(
            "DELETE FROM pending WHERE rid = ?1 AND ver <= ?2",
            params![rid, ver as i64],
        )?;
        Ok(())
    }

    fn retry_pending(&mut self, report: &mut SyncReport) -> Result<()> {
        let cutoff = self.now() - PENDING_TTL_MS;
        self.state
            .execute("DELETE FROM pending WHERE received_at < ?1", [cutoff])?;
        // 依赖可能是链式的（样例 → 改正对），多试几轮直到没有进展
        for _ in 0..4 {
            let rows: Vec<(u64, String, Incoming)> = self
                .state
                .prepare("SELECT seq, rid, ver, dev, coll, key, body FROM pending ORDER BY seq")?
                .query_map([], |r| {
                    let body: Option<String> = r.get(6)?;
                    Ok((
                        r.get::<_, i64>(0)? as u64,
                        r.get::<_, String>(1)?,
                        Incoming {
                            ver: r.get::<_, i64>(2)? as u64,
                            dev: r.get(3)?,
                            coll: r.get(4)?,
                            key: r.get(5)?,
                            body: body.and_then(|b| serde_json::from_str(&b).ok()),
                        },
                    ))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            if rows.is_empty() {
                break;
            }
            let before = rows.len();
            let deferred_before = report.deferred;
            self.merge(rows, report)?;
            // 重试里又被推迟的不重复计数
            let again = report.deferred - deferred_before;
            report.deferred = deferred_before;
            if again as usize >= before {
                break;
            }
        }
        report.deferred = self
            .state
            .query_row("SELECT COUNT(*) FROM pending", [], |r| r.get::<_, i64>(0))?
            as u64;
        Ok(())
    }

    // ---------------------------------------------------------------------
    // 模式、提示词
    // ---------------------------------------------------------------------

    /// 扫一遍应用的文档，改过的记下新版本（离线改的也在改动之后第一次同步时定版本）。
    fn stamp_docs(&mut self) -> Result<()> {
        let Some(docs) = self.docs.as_ref() else {
            return Ok(());
        };
        let me = self.get("device")?.unwrap_or_default();
        let mut changes = Vec::new();
        for coll in docs.collections() {
            let items = docs.list(coll).map_err(SyncError::Docs)?;
            let mut seen = BTreeSet::new();
            for (key, value) in items {
                let h = docs::hash(&value);
                let stored: Option<(String, bool)> = self
                    .state
                    .query_row(
                        "SELECT hash, deleted FROM docs WHERE coll = ?1 AND key = ?2",
                        params![coll, key],
                        |r| Ok((r.get(0)?, r.get::<_, i64>(1)? != 0)),
                    )
                    .optional()?;
                if stored.as_ref().is_none_or(|(sh, del)| *sh != h || *del) {
                    changes.push((coll, key.clone(), h, false));
                }
                seen.insert(key);
            }
            let known: Vec<String> = self
                .state
                .prepare("SELECT key FROM docs WHERE coll = ?1 AND deleted = 0")?
                .query_map([coll], |r| r.get(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            for k in known {
                if !seen.contains(&k) {
                    changes.push((coll, k, String::new(), true));
                }
            }
        }
        for (coll, key, h, deleted) in changes {
            let ver = self.tick()?;
            self.state.execute(
                "INSERT INTO docs (coll, key, hash, ver, dev, deleted, pushed) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0)
                 ON CONFLICT(coll, key) DO UPDATE SET hash = excluded.hash, ver = excluded.ver, dev = excluded.dev,
                    deleted = excluded.deleted, pushed = 0",
                params![coll, key, h, ver as i64, me, deleted],
            )?;
        }
        Ok(())
    }

    fn merge_doc(&mut self, inc: &Incoming) -> Result<Merge> {
        let stored: Option<(u64, String)> = self
            .state
            .query_row(
                "SELECT ver, dev FROM docs WHERE coll = ?1 AND key = ?2",
                params![inc.coll, inc.key],
                |r| Ok((r.get::<_, i64>(0)? as u64, r.get(1)?)),
            )
            .optional()?;
        if let Some((v, d)) = &stored {
            if !hlc::newer(inc.ver, &inc.dev, *v, d) {
                return Ok(Merge::KeptLocal);
            }
        }
        let docs = self.docs.as_mut().ok_or(SyncError::NotConfigured)?;
        let h = match &inc.body {
            Some(v) => {
                docs.put(&inc.coll, &inc.key, v).map_err(SyncError::Docs)?;
                docs::hash(v)
            }
            None => {
                docs.remove(&inc.coll, &inc.key).map_err(SyncError::Docs)?;
                String::new()
            }
        };
        self.state.execute(
            "INSERT INTO docs (coll, key, hash, ver, dev, deleted, pushed) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1)
             ON CONFLICT(coll, key) DO UPDATE SET hash = excluded.hash, ver = excluded.ver, dev = excluded.dev,
                deleted = excluded.deleted, pushed = 1",
            params![inc.coll, inc.key, h, inc.ver as i64, inc.dev, inc.body.is_none()],
        )?;
        Ok(Merge::Applied)
    }

    // ---------------------------------------------------------------------
    // 推送
    // ---------------------------------------------------------------------

    fn remaining(&self) -> Result<u64> {
        let mut n = 0;
        for db in &self.dbs {
            n += db.dirty_count()?;
        }
        n += self
            .state
            .query_row("SELECT COUNT(*) FROM docs WHERE pushed = 0", [], |r| {
                r.get::<_, i64>(0)
            })? as u64;
        Ok(n)
    }

    fn push(&mut self, report: &mut SyncReport) -> Result<()> {
        let limits = self.limits.clone().unwrap_or(Limits {
            max_body_bytes: 4 << 20,
            max_record_bytes: 256 << 10,
            max_push_records: 500,
            max_pull_records: 500,
            max_devices: 32,
            quota_bytes: u64::MAX,
            quota_records: u64::MAX,
            rate_per_minute: 600,
        });
        let max_records = self
            .options
            .push_batch
            .min(limits.max_push_records as usize)
            .max(1);
        // base64 和 JSON 的开销按 1.4 倍算，留余量
        let budget = (limits.max_body_bytes as usize) * 10 / 14 - 1024;
        let me = self.get("device")?.unwrap_or_default();
        let mut done = 0u64;
        loop {
            self.check_cancel()?;
            let mut batch: Vec<(Source, PushRecord)> = Vec::new();
            let mut bytes = 0usize;
            let mut skip: Vec<Vec<(String, String)>> = vec![vec![]; self.dbs.len()];
            #[allow(clippy::needless_range_loop)] // 循环里要可变地借 self 的别的字段
            'fill: for i in 0..self.dbs.len() {
                loop {
                    if batch.len() >= max_records || bytes >= budget {
                        break 'fill;
                    }
                    let want = (max_records - batch.len()).min(200);
                    let dirty = self.dbs[i].dirty_batch(want, &skip[i])?;
                    if dirty.is_empty() {
                        break;
                    }
                    for d in dirty {
                        skip[i].push((d.coll.clone(), d.key.clone()));
                        let Some(loaded) = self.dbs[i].load_for_push(&d)? else {
                            continue;
                        };
                        let meta_ver = self.dbs[i].meta(&d.coll, &d.key)?.map_or(0, |m| m.ver);
                        let ver = d.ver.max(meta_ver).max(1);
                        let body = match loaded {
                            Loaded::Live(v) => Some(v),
                            _ => None,
                        };
                        let rec = self.seal(&d.coll, &d.key, ver, body)?;
                        if rec_size(&rec) as u64 > limits.max_record_bytes {
                            log::warn!("sync record {}/{} is too large, not synced", d.coll, d.key);
                            self.dbs[i].drop_dirty(&d)?;
                            report.too_large += 1;
                            continue;
                        }
                        bytes += rec.blob.len() + 120;
                        batch.push((Source::Db(i, d, ver), rec));
                        if batch.len() >= max_records || bytes >= budget {
                            break 'fill;
                        }
                    }
                }
            }
            if batch.len() < max_records && bytes < budget {
                let rows: Vec<(String, String, u64, bool)> = self
                    .state
                    .prepare("SELECT coll, key, ver, deleted FROM docs WHERE pushed = 0 LIMIT ?1")?
                    .query_map([(max_records - batch.len()) as i64], |r| {
                        Ok((
                            r.get(0)?,
                            r.get(1)?,
                            r.get::<_, i64>(2)? as u64,
                            r.get::<_, i64>(3)? != 0,
                        ))
                    })?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                for (coll, key, ver, deleted) in rows {
                    let body = if deleted {
                        None
                    } else {
                        let docs = self.docs.as_ref().ok_or(SyncError::NotConfigured)?;
                        docs.list(&coll)
                            .map_err(SyncError::Docs)?
                            .into_iter()
                            .find(|(k, _)| *k == key)
                            .map(|(_, v)| v)
                    };
                    let rec = self.seal(&coll, &key, ver, body)?;
                    batch.push((Source::Doc(coll, key, ver), rec));
                }
            }
            if batch.is_empty() {
                break;
            }
            let records: Vec<PushRecord> = batch.iter().map(|(_, r)| r.clone()).collect();
            let resp = self.with_device(|api| api.push(records.clone()))?;
            report.clock_skew_ms = self.now() - resp.server_time;
            if resp.results.len() != batch.len() {
                return Err(SyncError::Api(ApiError::Decode(
                    "push results do not match the batch".into(),
                )));
            }
            // 每个库一个事务记版本
            let mut marks: Vec<Vec<(Dirty, u64, bool)>> = vec![vec![]; self.dbs.len()];
            for ((src, rec), res) in batch.into_iter().zip(resp.results) {
                if res.rid != rec.rid {
                    return Err(SyncError::Api(ApiError::Decode(
                        "push results out of order".into(),
                    )));
                }
                match res.status.as_str() {
                    status::STORED => report.pushed += 1,
                    status::DUPLICATE => report.duplicates += 1,
                    status::STALE => report.stale += 1,
                    other => {
                        return Err(SyncError::Api(ApiError::Decode(format!(
                            "unknown push status {other}"
                        ))))
                    }
                }
                match src {
                    Source::Db(i, d, ver) => marks[i].push((d, ver, rec.deleted)),
                    Source::Doc(coll, key, ver) => {
                        self.state.execute(
                            "UPDATE docs SET pushed = 1 WHERE coll = ?1 AND key = ?2 AND ver = ?3",
                            params![coll, key, ver as i64],
                        )?;
                    }
                }
            }
            for (db, list) in self.dbs.iter().zip(marks) {
                if !list.is_empty() {
                    db.in_tx(|db| {
                        for (d, ver, deleted) in &list {
                            db.mark_pushed(d, *ver, &me, *deleted)?;
                        }
                        Ok(())
                    })?;
                }
            }
            done += records.len() as u64;
            let remaining = self.remaining()?;
            self.emit(Progress::Pushing { done, remaining });
        }
        Ok(())
    }

    fn seal(&self, coll: &str, key: &str, ver: u64, body: Option<Value>) -> Result<PushRecord> {
        let s = self.session()?;
        let rid = crypto::rid(&s.keys, coll, key);
        let deleted = body.is_none();
        let blob = crypto::seal(
            &s.keys,
            &Meta {
                rid: &rid,
                ver,
                device: &s.device,
                deleted,
            },
            &Plain {
                c: coll.to_string(),
                k: key.to_string(),
                d: body,
            },
        );
        Ok(PushRecord {
            rid: hex(&rid),
            ver,
            deleted,
            blob: b64(&blob),
        })
    }

    // ---------------------------------------------------------------------
    // 设备、换密钥、退出
    // ---------------------------------------------------------------------

    pub fn devices(&mut self) -> Result<Vec<DeviceView>> {
        self.ensure_registered()?;
        let resp = self.with_device(|api| api.devices())?;
        let s = self.session()?;
        let me = s.api.device().to_string();
        Ok(resp
            .devices
            .into_iter()
            .map(|d| {
                let info = parse_id(&d.id)
                    .zip(unb64(&d.info))
                    .and_then(|(id, blob)| crypto::open_device(&s.keys, &id, &blob).ok())
                    .unwrap_or_default();
                DeviceView {
                    this_device: d.id == me,
                    id: d.id,
                    name: info.name,
                    platform: info.platform,
                    created_at: d.created_at,
                    last_seen: d.last_seen,
                    revoked: d.revoked,
                }
            })
            .collect())
    }

    /// 撤销一台设备（它之后的请求都会被拒）。注意：它还拿着同步密钥，真要防它就换密钥（[`Engine::rotate`]）。
    pub fn revoke(&mut self, device: &str) -> Result<()> {
        self.ensure_registered()?;
        self.with_device(|api| api.revoke(device))?;
        Ok(())
    }

    /// 换密钥：先同步一次拿到最新，生成新密钥、新同步空间，把本机全部数据（含一年内的删除标记）推上去，
    /// 再清空并关闭旧空间。返回新的配对信息，其他设备要重新配对。
    pub fn rotate(&mut self) -> Result<(Pairing, SyncReport)> {
        self.sync()?;
        let old = self.session.take().ok_or(SyncError::NotConfigured)?;
        let mut account = old.account.clone();
        account.key = SyncKey::generate();
        self.set_account(account.clone())?;
        let report = match self.sync() {
            Ok(r) => r,
            Err(e) => {
                // 新空间没推完：旧空间不动，下次再试
                return Err(e);
            }
        };
        match old.api.delete_space() {
            Ok(_) => {}
            Err(e) if e.code() == Some(code::SPACE_CLOSED) => {}
            Err(e) => log::warn!("rotated the sync key but could not close the old space: {e}"),
        }
        Ok((account.pairing(), report))
    }

    /// 退出同步。`wipe_server`：清空并关闭服务端的同步空间（所有设备都会停止同步）。
    pub fn leave(&mut self, wipe_server: bool) -> Result<()> {
        if wipe_server {
            match self.session()?.api.delete_space() {
                Ok(_) => {}
                Err(e) if e.code() == Some(code::SPACE_CLOSED) => {}
                Err(e) => return Err(e.into()),
            }
        }
        for db in &self.dbs {
            db.disable()?;
        }
        self.state.execute_batch(
            "DELETE FROM pending; DELETE FROM docs;
             DELETE FROM state WHERE key IN ('space', 'device', 'cursor', 'registered', 'last_sync');",
        )?;
        self.session = None;
        self.limits = None;
        Ok(())
    }

    /// 服务端的用量（给设置页）。
    pub fn server_status(&mut self) -> Result<protocol::SpaceStatus> {
        self.ensure_registered()?;
        self.with_device(|api| api.status())
    }

    /// 测试和诊断用：本地某个库里某条记录的同步元数据。
    pub fn row_meta(&self, coll: &str, key: &str) -> Result<Option<crate::local::RowMeta>> {
        for db in &self.dbs {
            if db.handles(coll) {
                return Ok(db.meta(coll, key)?);
            }
        }
        Ok(None)
    }
}

enum Source {
    Db(usize, Dirty, u64),
    Doc(String, String, u64),
}

fn rec_size(r: &PushRecord) -> usize {
    // blob 是 base64，解出来的字节数
    r.blob.len() / 4 * 3
}
