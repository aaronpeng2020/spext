//! 同步引擎：注册设备、拉取合并、推送、换密钥、退出。线程模型：一个 [`Engine`] 只在一个线程上用
//! （阻塞的网络请求），应用在自己的后台线程里调 [`Engine::sync`]。说明见 docs/m5.md「给工作包 2 的接口说明」。

use crate::crypto::{self, DeviceInfo, Meta, Plain};
use crate::docs::{self, DocProvider};
use crate::hlc::{self, Clock};
use crate::key::{hex, unhex, Derived, Pairing, SyncKey};
use crate::local::history::HistoryAdapter;
use crate::local::lexicon::LexiconAdapter;
use crate::local::{describe_error, ApplyEffects, Dirty, Enroll, Incoming, Loaded, LocalDb, Merge};
use crate::protocol::{self, code, status, Limits, PushRecord, PROTOCOL_VERSION};
use crate::transport::{b64, check_server, unb64, Api, ApiError, RawClient};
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
    /// 一次同步最多拉几页（剩下的下次接着拉）：服务端一直说「还有」也不会没完没了
    pub max_pull_pages: u32,
    /// 允许对非回环地址用 `http://`（局域网自部署、用户明确打开「不安全的连接」时）。默认关：只走 https
    pub allow_insecure_http: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            page_size: 500,
            push_batch: 500,
            max_rounds: 3,
            max_pull_pages: 10_000,
            allow_insecure_http: false,
        }
    }
}

/// 加入一个同步空间前给用户看的（协议 §2.2）：要连到哪里、本机有多少数据会传上去。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JoinPreview {
    /// 服务端的基础地址
    pub server: String,
    /// 主机名（界面上醒目地显示）
    pub host: String,
    /// 是 https
    pub secure: bool,
    /// 就是现在这个同步空间（重新输入了同一个密钥）：什么都不会变
    pub same_space: bool,
    /// 选「上传本机已有数据」时，会推上去多少条（历史、词库、模式、提示词……）
    pub local_records: u64,
}

/// 加入的选项。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JoinOptions {
    /// 把本机已有的数据传上去。为假时只同步加入之后的改动；以后可以用 [`Engine::upload_existing`] 再传
    pub upload_existing: bool,
}

/// 换密钥的结果。不管成没成功，**新密钥都已经生效**：应用要马上把 `pairing.key` 存进钥匙串。
#[derive(Debug, Clone)]
pub struct Rotation {
    /// 新的配对信息（新密钥）
    pub pairing: Pairing,
    /// 新空间同步完了
    pub report: Option<SyncReport>,
    /// 新空间还没推完（网络断了之类）：之后的 [`Engine::sync`] 会接着推，推完再关旧空间
    pub error: Option<SyncError>,
    /// 旧空间已经清空并关闭（为假时引擎记着，之后每次同步成功后重试，见 [`SyncReport::old_spaces_open`]）
    pub old_space_closed: bool,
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
    /// 服务端地址不安全或不合法（不是 https，见 [`crate::transport::check_server`]）
    BadServer(String),
    /// 本机的时钟比服务器快了一天以上，推上去的改动会被拒收：请用户校准时间
    ClockAhead,
    /// 服务端的同步空间数满了，不能新建
    ServerFull,
    /// 服务端一天之内第二次「回退」（数据比本机记得的还旧）：不再自动全量重推，等用户处理
    ServerRewound,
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
            SyncError::BadServer(e) => write!(f, "unacceptable sync server address: {e}"),
            SyncError::ClockAhead => write!(
                f,
                "this computer's clock is more than a day ahead of the server"
            ),
            SyncError::ServerFull => write!(f, "the sync server cannot create more sync spaces"),
            SyncError::ServerRewound => write!(
                f,
                "the sync server lost data again; automatic re-upload paused"
            ),
        }
    }
}

impl std::error::Error for SyncError {}

impl From<rusqlite::Error> for SyncError {
    fn from(e: rusqlite::Error) -> Self {
        // 不用 to_string()：SQLite 的语法错误会把语句原文（可能含用户内容）带出来
        SyncError::Db(describe_error(&e))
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
            Some(code::TOO_MANY_SPACES) => SyncError::ServerFull,
            Some(code::CLOCK_AHEAD) => SyncError::ClockAhead,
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
    /// 先放着的：依赖还没到、本版本不认识的集合或密文格式（升级后能用上）
    pub deferred: u64,
    /// 解不开的（被篡改、或者密钥不对）或内容不合法的：跳过，不影响其他记录
    pub rejected: u64,
    /// 写本地库出错的（只跳过这几条，放进待处理，之后每次同步重试）
    pub failed: u64,
    /// 版本号超前本机时间一天以上的：隔离起来、不推进时钟，等本机时间赶上再合并
    pub quarantined: u64,
    /// 推上去的
    pub pushed: u64,
    /// 服务端已经有了的（重复推送）
    pub duplicates: u64,
    /// 服务端有更新的
    pub stale: u64,
    /// 单条太大、推不上去的（留着待推送标记，服务端放宽限制后会推上去）
    pub too_large: u64,
    /// 有远端改动合并进来的集合（应用据此刷新缓存：词库快照、历史页、模式）
    pub changed: BTreeSet<String>,
    /// 被远端删掉的历史条目的录音文件名（应用删掉本机的录音）
    pub removed_files: Vec<String>,
    /// 服务端的数据比本机记得的还旧（服务端从备份恢复了）：本机已把全部数据重新推上去
    pub rewound: bool,
    /// 本机时间减服务端时间（毫秒）
    pub clock_skew_ms: i64,
    /// 换密钥后还没能关掉的旧同步空间个数（每次同步成功后重试）
    pub old_spaces_open: u32,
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
    /// 设备信息解开了（是知道同步密钥的设备写的）。为假时名字、平台为空，界面上显示「无法验证」：
    /// 设备列表由服务端给，服务端可以列出不存在的设备、藏起设备、改「已撤销」和时间（协议 §8）
    pub verified: bool,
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
-- 先放着的远端记录。kind：wait 依赖还没到（30 天没等到就丢）；unknown 不认识的集合；blob 不认识的密文格式
-- （原样留着密文）；future 版本号超前太多；failed 写本地库出错。后四种不过期。
CREATE TABLE IF NOT EXISTS pending (
    rid TEXT PRIMARY KEY,
    seq INTEGER NOT NULL,
    ver INTEGER NOT NULL,
    dev TEXT NOT NULL,
    coll TEXT NOT NULL,
    key TEXT NOT NULL,
    body TEXT,
    received_at INTEGER NOT NULL,
    kind TEXT NOT NULL DEFAULT 'wait',
    deleted INTEGER NOT NULL DEFAULT 0,
    blob TEXT
);
-- 换密钥后待关闭的旧同步空间。存的是旧空间的访问凭证（不是密钥，解不开数据），关掉后删除。
-- closer：本机在旧空间被撤销了时，用这个新的设备 id（和预先加密好的设备信息）注册后再关
CREATE TABLE IF NOT EXISTS old_spaces (
    space TEXT PRIMARY KEY,
    server TEXT NOT NULL,
    auth TEXT NOT NULL,
    device TEXT NOT NULL,
    closer TEXT NOT NULL,
    closer_info TEXT NOT NULL,
    added_at INTEGER NOT NULL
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

/// 一个依赖等了这么久还没到就扔掉（比如它依赖的条目在别的设备上早被删了）。只对 `wait` 这一种。
const PENDING_TTL_MS: i64 = 30 * 24 * 3600 * 1000;

/// 自动全量重推（服务端回退）最多一天一次：恶意的服务端每次回一个偏小的 head 也只能逼一次。
const REWIND_COOLDOWN_MS: i64 = 24 * 3600 * 1000;

/// 推送前看版本号有没有超前服务器时间太多时留的余量。
const FUTURE_MARGIN_MS: i64 = 3600 * 1000;

mod kind {
    pub const WAIT: &str = "wait";
    pub const UNKNOWN: &str = "unknown";
    pub const BLOB: &str = "blob";
    pub const FUTURE: &str = "future";
    pub const FAILED: &str = "failed";
}

/// 解一条拉到的记录的结果。
enum Decoded {
    Ok(Incoming),
    /// 解不开、对不上（篡改、调包、密钥不对）
    Rejected,
    /// 密文格式是以后的版本：原样留着等升级
    Unknown,
}

/// 拉取的「锚」：游标那一条记录（序号、记录 id、版本、设备）。下次从游标前一位开始拉，
/// 看那个序号上还是不是这条，服务端从备份恢复后序号被重新用掉了就能发现（协议 §5.5）。
#[derive(Debug, Clone, PartialEq, Eq)]
struct Anchor {
    seq: u64,
    rid: String,
    ver: u64,
    device: String,
}

impl Anchor {
    fn encode(&self) -> String {
        format!("{} {} {} {}", self.seq, self.rid, self.ver, self.device)
    }
    fn decode(s: &str) -> Option<Self> {
        let mut it = s.split(' ');
        Some(Anchor {
            seq: it.next()?.parse().ok()?,
            rid: it.next()?.to_string(),
            ver: it.next()?.parse().ok()?,
            device: it.next()?.to_string(),
        })
    }
}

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
    /// 最近一次响应里的服务器时间
    server_time: Option<i64>,
    /// 什么时候拿的 `limits`（一小时后重新拿：服务端放宽了限制，之前太大的记录就能推上去）
    limits_at: i64,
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
            server_time: None,
            limits_at: 0,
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

    /// 设置账户：应用每次启动时恢复账户，或者用户在本机**自己**开同步（生成新密钥）时调。
    /// 同步空间和上次不同（第一次、换了密钥）时：新的设备 id、游标归零、本地数据全部标成要推送。返回同步空间是否变了。
    ///
    /// 加入**别人给的**配对链接（扫码、粘贴）不要用这个，用 [`Engine::preview_join`] + [`Engine::join`]：
    /// 链接可能装着别人的密钥和服务器，直接加入会把本机全部数据传给他（协议 §2.2）。
    pub fn set_account(&mut self, account: Account) -> Result<bool> {
        self.attach(account, Enroll::Auto)
    }

    /// 加入前的预览：服务器是哪个、本机有多少数据会传上去。不联网、不改任何东西。
    pub fn preview_join(&mut self, account: &Account) -> Result<JoinPreview> {
        let url = check_server(&account.server, self.options.allow_insecure_http)
            .map_err(SyncError::BadServer)?;
        let space = account.key.derive().space_hex();
        let same_space = self.get("space")?.as_deref() == Some(space.as_str());
        let mut local_records = 0;
        if !same_space {
            let now = self.now();
            for db in &mut self.dbs {
                local_records += db.enroll_preview(&space, now, Enroll::Auto)?;
            }
            if let Some(docs) = self.docs.as_ref() {
                for coll in docs.collections() {
                    local_records += docs.list(coll).map_err(SyncError::Docs)?.len() as u64;
                }
            }
        }
        Ok(JoinPreview {
            server: account.server.clone(),
            host: url.host,
            secure: url.secure,
            same_space,
            local_records,
        })
    }

    /// 用户在预览之后确认加入。`upload_existing` 为假时本机已有的数据不上传（之后的改动照常同步）。返回同步空间是否变了。
    pub fn join(&mut self, account: Account, options: JoinOptions) -> Result<bool> {
        self.attach(
            account,
            if options.upload_existing {
                Enroll::Auto
            } else {
                Enroll::Skip
            },
        )
    }

    /// 加入时没上传的已有数据，现在传上去。
    pub fn upload_existing(&mut self) -> Result<()> {
        let space = self.session()?.keys.space_hex();
        let now = self.now();
        for db in &mut self.dbs {
            db.enable(&space, now, Enroll::Existing)?;
        }
        let zero: Vec<(String, String)> = self
            .state
            .prepare("SELECT coll, key FROM docs WHERE ver = 0")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        for (coll, key) in zero {
            let v = self.tick()?;
            self.state.execute(
                "UPDATE docs SET ver = ?3 WHERE coll = ?1 AND key = ?2",
                params![coll, key, v as i64],
            )?;
        }
        self.state.execute("UPDATE docs SET pushed = 0", [])?;
        Ok(())
    }

    fn attach(&mut self, account: Account, mode: Enroll) -> Result<bool> {
        check_server(&account.server, self.options.allow_insecure_http)
            .map_err(SyncError::BadServer)?;
        let keys = account.key.derive();
        let space = keys.space_hex();
        let changed = self.get("space")?.as_deref() != Some(space.as_str());
        if changed {
            let dev = hex(&random_id());
            let docs = if mode == Enroll::Skip {
                "UPDATE docs SET pushed = 1;"
            } else {
                "UPDATE docs SET pushed = 0;"
            };
            self.state.execute_batch(&format!(
                "DELETE FROM pending; {docs}
                 DELETE FROM state WHERE key IN ('cursor', 'anchor', 'registered', 'last_sync', 'last_rewind');"
            ))?;
            self.put("space", &space)?;
            self.put("device", &dev)?;
            if mode == Enroll::Skip {
                self.adopt_docs()?;
            }
        }
        if self
            .session
            .as_ref()
            .is_none_or(|s| s.account.server != account.server)
        {
            self.limits = None;
            self.server_time = None;
        }
        let device_hex = self.get("device")?.unwrap_or_default();
        let device = parse_id(&device_hex).ok_or_else(|| SyncError::Db("bad device id".into()))?;
        let now = self.now();
        for db in &mut self.dbs {
            db.device = device_hex.clone();
            db.enable(&space, now, mode)?;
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

    /// 加入时不上传：把应用现有的模式、提示词记成「已经同步过」（版本 0，远端有同一个的话远端赢），之后改了才推。
    fn adopt_docs(&mut self) -> Result<()> {
        let Some(docs) = self.docs.as_ref() else {
            return Ok(());
        };
        let mut current = Vec::new();
        for coll in docs.collections() {
            for (key, value) in docs.list(coll).map_err(SyncError::Docs)? {
                current.push((coll, key, docs::hash(&value)));
            }
        }
        self.state
            .execute("UPDATE docs SET deleted = 1, hash = '', pushed = 1", [])?;
        for (coll, key, h) in current {
            self.state.execute(
                "INSERT INTO docs (coll, key, hash, ver, dev, deleted, pushed) VALUES (?1, ?2, ?3, 0, '', 0, 1)
                 ON CONFLICT(coll, key) DO UPDATE SET hash = excluded.hash, deleted = 0, pushed = 1",
                params![coll, key, h],
            )?;
        }
        Ok(())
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
        let now = self.now();
        if self.limits.is_none() || now.saturating_sub(self.limits_at).abs() > 3600 * 1000 {
            let info = self.session()?.api.info()?;
            if !info.protocols.contains(&PROTOCOL_VERSION) {
                return Err(SyncError::ProtocolUnsupported(info.protocols));
            }
            // 限制值不能全信：低于协议下限的服务端不合规（例如报 0 会让所有改动都「太大」），太大的压到客户端上限
            let limits = info
                .limits
                .effective()
                .map_err(|e| SyncError::Api(ApiError::Decode(e)))?;
            self.limits = Some(limits);
            self.limits_at = now;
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
        // 换密钥后旧空间没关掉的：新空间同步成功了才关（协议 §7）
        report.old_spaces_open = self.close_old_spaces()?;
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

    fn note_server_time(&mut self, server_time: i64, report: &mut SyncReport) {
        self.server_time = Some(server_time);
        report.clock_skew_ms = self.now().saturating_sub(server_time);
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
            .max(2);
        let mut check_anchor = true;
        for _ in 0..self.options.max_pull_pages.max(1) {
            self.check_cancel()?;
            let cursor = self.get_u64("cursor")?;
            // 每次同步的第一页从游标前一位拉，看游标那一条还在不在（发现服务端回退，协议 §5.5）
            let anchor = if check_anchor && cursor > 0 {
                self.get("anchor")?
                    .and_then(|a| Anchor::decode(&a))
                    .filter(|a| a.seq == cursor)
            } else {
                None
            };
            check_anchor = false;
            let after = if anchor.is_some() { cursor - 1 } else { cursor };
            let resp = self.with_device(|api| api.pull(after, limit))?;
            self.note_server_time(resp.server_time, report);
            let mut records = resp.records;
            let mut rewound = resp.head < cursor;
            let mut skipped_anchor = false;
            if let (Some(a), false) = (&anchor, rewound) {
                match records.first() {
                    Some(r) if r.seq == cursor => {
                        if r.rid != a.rid || r.ver != a.ver || r.device != a.device {
                            // 同一个序号上换了一条记录：服务端从备份恢复过，序号被重新发了
                            rewound = true;
                        } else {
                            records.remove(0);
                            skipped_anchor = true;
                        }
                    }
                    // 游标那一条后来被改过（挪到了更大的序号），正常
                    Some(r) if r.seq > cursor => {}
                    // head 不比游标小，但游标及以后什么都没有：诚实的服务端不会这样（记录只会挪到更大的序号）
                    None => rewound = true,
                    Some(_) => {
                        return Err(SyncError::Api(ApiError::Decode(
                            "pull returned records at or before the cursor".into(),
                        )))
                    }
                }
            }
            if rewound {
                // 服务端回退了（从备份恢复）：它丢了的东西本机还有，全部重推
                log::warn!(
                    "sync server lost data (head {}, our cursor {cursor}); re-pushing everything",
                    resp.head
                );
                let now = self.now();
                if let Some(last) = self.get("last_rewind")?.and_then(|v| v.parse::<i64>().ok()) {
                    if now.saturating_sub(last) < REWIND_COOLDOWN_MS {
                        return Err(SyncError::ServerRewound);
                    }
                }
                self.put("last_rewind", &now.to_string())?;
                report.rewound = true;
                self.reenroll()?;
                continue;
            }
            // 进展检查：序号必须都在游标之后、严格递增，否则服务端在原地打转
            let mut prev = cursor;
            for r in &records {
                if r.seq <= prev {
                    return Err(SyncError::Api(ApiError::Decode(
                        "pull made no progress (sequence numbers not increasing)".into(),
                    )));
                }
                prev = r.seq;
            }
            if records.is_empty() {
                if resp.more && skipped_anchor {
                    continue;
                }
                break;
            }
            let last = records.last().map(|r| Anchor {
                seq: r.seq,
                rid: r.rid.clone(),
                ver: r.ver,
                device: r.device.clone(),
            });
            let mut incoming = Vec::with_capacity(records.len());
            for r in &records {
                match self.decode(&r.rid, r.ver, &r.device, r.deleted, &r.blob) {
                    Decoded::Ok(x) => incoming.push((r.seq, r.rid.clone(), x)),
                    Decoded::Rejected => report.rejected += 1,
                    Decoded::Unknown => {
                        self.save_raw(r)?;
                        report.deferred += 1;
                    }
                }
            }
            report.pulled += records.len() as u64;
            self.merge(incoming, report)?;
            if let Some(a) = last {
                self.put("cursor", &a.seq.to_string())?;
                self.put("anchor", &a.encode())?;
                self.emit(Progress::Pulling {
                    cursor: a.seq,
                    head: resp.head,
                });
            }
            if !resp.more {
                break;
            }
        }
        Ok(())
    }

    /// 不认识的密文格式：原样存进待处理（升级后能解开），游标照样往前。
    fn save_raw(&self, r: &protocol::PulledRecord) -> Result<()> {
        self.state.execute(
            "INSERT INTO pending (rid, seq, ver, dev, coll, key, body, received_at, kind, deleted, blob)
             VALUES (?1, ?2, ?3, ?4, '', '', NULL, ?5, ?6, ?7, ?8)
             ON CONFLICT(rid) DO UPDATE SET seq = excluded.seq, ver = excluded.ver, dev = excluded.dev,
                coll = '', key = '', body = NULL, received_at = excluded.received_at, kind = excluded.kind,
                deleted = excluded.deleted, blob = excluded.blob
             WHERE excluded.ver > pending.ver OR (excluded.ver = pending.ver AND excluded.dev >= pending.dev)",
            params![
                r.rid,
                r.seq as i64,
                r.ver as i64,
                r.device,
                self.now(),
                kind::BLOB,
                r.deleted,
                r.blob
            ],
        )?;
        Ok(())
    }

    /// 解开一条拉到的记录。
    fn decode(&self, rid: &str, ver: u64, device: &str, deleted: bool, blob: &str) -> Decoded {
        let Some(s) = self.session.as_ref() else {
            return Decoded::Rejected;
        };
        let (Some(rid_b), Some(dev_b), Some(blob)) = (parse_id(rid), parse_id(device), unb64(blob))
        else {
            return Decoded::Rejected;
        };
        // 0 和超过 2^63−1 的版本号协议不允许（存进 SQLite 会变成负数）
        if ver == 0 || ver > i64::MAX as u64 {
            return Decoded::Rejected;
        }
        let meta = Meta {
            rid: &rid_b,
            ver,
            device: &dev_b,
            deleted,
        };
        match crypto::open(&s.keys, &meta, &blob) {
            Ok(Plain { c, k, d }) => Decoded::Ok(Incoming {
                coll: c,
                key: k,
                ver,
                dev: device.to_string(),
                body: d,
            }),
            Err(crypto::CryptoError::UnknownVersion(v)) => {
                log::info!(
                    "sync record {rid} uses ciphertext format {v}; kept for a newer version"
                );
                Decoded::Unknown
            }
            Err(e) => {
                log::warn!("rejected sync record {rid}: {e}");
                Decoded::Rejected
            }
        }
    }

    fn reenroll(&mut self) -> Result<()> {
        let space = self.get("space")?.unwrap_or_default();
        let now = self.now();
        for db in &mut self.dbs {
            db.enable(&space, now, Enroll::Rewind)?;
        }
        self.state.execute_batch(
            "UPDATE docs SET pushed = 0; DELETE FROM state WHERE key IN ('cursor', 'anchor');",
        )?;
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
        let now = self.now();
        for (seq, rid, inc) in items {
            if hlc::too_far_ahead(inc.ver, now) {
                // 版本号超前本机时间一天以上：不合并、不推进时钟，留着等时间赶上（协议 §4）
                self.save_pending(seq, &rid, &inc, kind::FUTURE)?;
                report.quarantined += 1;
                continue;
            }
            if let Some(i) = self.dbs.iter().position(|d| d.handles(&inc.coll)) {
                per_db[i].push((seq, rid, inc));
            } else if doc_colls.contains(&inc.coll.as_str()) {
                doc_items.push((seq, rid, inc));
            } else {
                // 不认识的集合（新版本客户端加的、或本机没接这个库）：留着，以后升级了能用上
                self.save_pending(seq, &rid, &inc, kind::UNKNOWN)?;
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
                if matches!(m, Merge::Applied | Merge::KeptLocal | Merge::Skipped) {
                    max_ver = max_ver.max(inc.ver);
                }
                self.account_merge(m, seq, &rid, &inc, report)?;
            }
        }
        for (seq, rid, inc) in doc_items {
            let m = self.merge_doc(&inc)?;
            max_ver = max_ver.max(inc.ver);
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
                self.save_pending(seq, rid, inc, kind::WAIT)?;
            }
            Merge::Rejected => {
                report.rejected += 1;
                log::warn!("rejected a synced {} record: invalid content", inc.coll);
                self.drop_pending(rid, inc.ver)?;
            }
            Merge::Failed(why) => {
                // 只跳过这一条，放进待处理，之后每次同步再试（日志里不带主键和内容）
                report.failed += 1;
                log::warn!("could not apply a synced {} record: {why}", inc.coll);
                self.save_pending(seq, rid, inc, kind::FAILED)?;
            }
        }
        Ok(())
    }

    fn save_pending(&self, seq: u64, rid: &str, inc: &Incoming, kind: &str) -> Result<()> {
        // 同一个版本重新放进来时（重试又没成）received_at 不变：等依赖的 30 天从第一次收到算
        self.state.execute(
            "INSERT INTO pending (rid, seq, ver, dev, coll, key, body, received_at, kind, deleted, blob)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, NULL)
             ON CONFLICT(rid) DO UPDATE SET seq = excluded.seq, ver = excluded.ver, dev = excluded.dev,
                coll = excluded.coll, key = excluded.key, body = excluded.body, kind = excluded.kind,
                deleted = excluded.deleted, blob = NULL,
                received_at = CASE WHEN excluded.ver = pending.ver AND excluded.dev = pending.dev
                                   THEN pending.received_at ELSE excluded.received_at END
             WHERE excluded.ver > pending.ver OR (excluded.ver = pending.ver AND excluded.dev >= pending.dev)",
            params![
                rid,
                seq as i64,
                inc.ver as i64,
                inc.dev,
                inc.coll,
                inc.key,
                inc.body.as_ref().map(|b| b.to_string()),
                self.now(),
                kind,
                inc.body.is_none()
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
        // 只有「等依赖」的会过期；不认识的集合 / 密文格式、超前的、写不进去的一直留着（协议 §6.1、§6.4）
        let cutoff = self.now().saturating_sub(PENDING_TTL_MS);
        self.state.execute(
            "DELETE FROM pending WHERE kind = ?1 AND received_at < ?2",
            params![kind::WAIT, cutoff],
        )?;
        // 不认识的密文格式：再解一次（升级以后就能解开）
        let raw: Vec<(String, u64, String, bool, String)> = self
            .state
            .prepare("SELECT rid, ver, dev, deleted, blob FROM pending WHERE kind = ?1")?
            .query_map([kind::BLOB], |r| {
                Ok((
                    r.get(0)?,
                    r.get::<_, i64>(1)? as u64,
                    r.get(2)?,
                    r.get::<_, i64>(3)? != 0,
                    r.get::<_, Option<String>>(4)?.unwrap_or_default(),
                ))
            })?
            .collect::<rusqlite::Result<_>>()?;
        for (rid, ver, dev, deleted, blob) in raw {
            match self.decode(&rid, ver, &dev, deleted, &blob) {
                Decoded::Ok(inc) => self.save_pending(0, &rid, &inc, kind::WAIT)?,
                Decoded::Rejected => {
                    report.rejected += 1;
                    self.state
                        .execute("DELETE FROM pending WHERE rid = ?1", [&rid])?;
                }
                Decoded::Unknown => {}
            }
        }
        // 依赖可能是链式的（样例 → 改正对），多试几轮直到没有进展
        for _ in 0..4 {
            let rows: Vec<(u64, String, Incoming)> = self
                .state
                .prepare("SELECT seq, rid, ver, dev, coll, key, body FROM pending WHERE kind != ?1 ORDER BY seq")?
                .query_map([kind::BLOB], |r| {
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
            let counts = (report.deferred, report.failed, report.quarantined);
            self.merge(rows, report)?;
            // 重试里又放回去的不重复计数（最后按待处理表重新数）
            let again = (report.deferred - counts.0)
                + (report.failed - counts.1)
                + (report.quarantined - counts.2);
            (report.deferred, report.failed, report.quarantined) = counts;
            if again as usize >= before {
                break;
            }
        }
        let count = |kinds: &[&str]| -> Result<u64> {
            let mut n = 0;
            for k in kinds {
                n += self.state.query_row(
                    "SELECT COUNT(*) FROM pending WHERE kind = ?1",
                    [k],
                    |r| r.get::<_, i64>(0),
                )? as u64;
            }
            Ok(n)
        };
        report.deferred = count(&[kind::WAIT, kind::UNKNOWN, kind::BLOB])?;
        report.quarantined = count(&[kind::FUTURE])?;
        report.failed = count(&[kind::FAILED])?;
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

    /// 待推送的改动里有版本号超前服务器时间太多的（本机时钟曾经快过）：钟现在对了就换成新版本号，
    /// 钟还是快的就报 [`SyncError::ClockAhead`]（协议 §4）。
    fn rebase_future(&mut self) -> Result<()> {
        let Some(server_time) = self.server_time else {
            return Ok(());
        };
        let limit_ms = server_time.saturating_add(hlc::MAX_FUTURE_MS - FUTURE_MARGIN_MS);
        let limit = hlc::from_ms(limit_ms);
        let mut max = 0;
        for db in &self.dbs {
            max = max.max(db.max_dirty_ver()?);
        }
        let docs_max: i64 = self.state.query_row(
            "SELECT COALESCE(MAX(ver), 0) FROM docs WHERE pushed = 0",
            [],
            |r| r.get(0),
        )?;
        max = max.max(docs_max.max(0) as u64);
        if max <= limit {
            return Ok(());
        }
        if self.now() > limit_ms {
            return Err(SyncError::ClockAhead);
        }
        let base = hlc::from_ms(self.now());
        let mut n = 0;
        for db in &self.dbs {
            n += db.rebase_future(limit, base)?;
        }
        if self.get_u64("hlc")? > limit {
            self.put("hlc", &base.to_string())?;
        }
        let docs: Vec<(String, String)> = self
            .state
            .prepare("SELECT coll, key FROM docs WHERE pushed = 0 AND ver > ?1")?
            .query_map([limit as i64], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        for (coll, key) in docs {
            let v = self.tick()?;
            self.state.execute(
                "UPDATE docs SET ver = ?3 WHERE coll = ?1 AND key = ?2",
                params![coll, key, v as i64],
            )?;
            n += 1;
        }
        log::warn!(
            "the clock was ahead earlier; re-stamped {n} local changes with current versions"
        );
        Ok(())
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
        self.rebase_future()?;
        let max_records = self
            .options
            .push_batch
            .min(limits.max_push_records as usize)
            .max(1);
        // base64 和 JSON 的开销按 1.4 倍算，留余量（限制值已经检查过，这里再饱和一次）
        let budget = ((limits.max_body_bytes.min(1 << 40) as usize) / 14 * 10)
            .saturating_sub(1024)
            .max(1);
        let me = self.get("device")?.unwrap_or_default();
        let mut done = 0u64;
        // 太大的留着待推送标记，这次同步里不再挑它们
        let mut too_large: Vec<Vec<(String, String)>> = vec![vec![]; self.dbs.len()];
        loop {
            self.check_cancel()?;
            let mut batch: Vec<(Source, PushRecord)> = Vec::new();
            let mut bytes = 0usize;
            let mut skip: Vec<Vec<(String, String)>> = too_large.clone();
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
                        let size = rec_size(&rec) as u64;
                        if size > limits.max_record_bytes {
                            // 不清待推送标记：服务端的限制可能放宽（或者之前报错了），之后还会再试。日志里不打主键（词库的主键就是词本身）
                            log::warn!(
                                "a {} record is too large to sync ({size} bytes, limit {})",
                                d.coll,
                                limits.max_record_bytes
                            );
                            too_large[i].push((d.coll.clone(), d.key.clone()));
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
            self.note_server_time(resp.server_time, report);
            if resp.results.len() != batch.len() {
                return Err(SyncError::Api(ApiError::Decode(
                    "push results do not match the batch".into(),
                )));
            }
            // 每个库一个事务记版本
            let mut marks: Vec<Vec<(Dirty, u64, bool)>> = vec![vec![]; self.dbs.len()];
            // 刚存下的记录紧接着游标（中间没有别的设备的）：游标和锚直接挪到自己推的最后一条。
            // 这样服务端回退到这次推送之前时，下次拉取也能从锚发现（协议 §5.5）
            let cursor = self.get_u64("cursor")?;
            let mut chain = Some(cursor);
            let mut anchor = None;
            for ((src, rec), res) in batch.into_iter().zip(resp.results) {
                if res.rid != rec.rid {
                    return Err(SyncError::Api(ApiError::Decode(
                        "push results out of order".into(),
                    )));
                }
                chain = match chain {
                    Some(c) if res.status == status::STORED && res.seq == c.saturating_add(1) => {
                        anchor = Some(Anchor {
                            seq: res.seq,
                            rid: rec.rid.clone(),
                            ver: rec.ver,
                            device: me.clone(),
                        });
                        Some(res.seq)
                    }
                    _ => None,
                };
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
            if let Some(a) = anchor {
                self.put("cursor", &a.seq.to_string())?;
                self.put("anchor", &a.encode())?;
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
                    .and_then(|(id, blob)| crypto::open_device(&s.keys, &id, &blob).ok());
                let verified = info.is_some();
                let info = info.unwrap_or_default();
                DeviceView {
                    this_device: d.id == me,
                    verified,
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

    /// 换密钥（协议 §7）：先同步一次拿到最新，生成新密钥、新同步空间，把本机全部数据（含一年内的删除标记）推上去，
    /// 再清空并关闭旧空间。
    ///
    /// - 旧空间同步遇到永久性错误（本机被撤销、空间已关、凭证不对、配额满）时照样换：换密钥常常正是因为出了事。
    ///   网络之类的暂时错误返回 `Err`，什么都没变。
    /// - 返回 `Ok` 时**新密钥已经生效**（哪怕新空间没推完）：应用要马上把 [`Rotation::pairing`] 存进钥匙串。
    /// - 旧空间要等新空间推完才关；没关掉的记在 sync.db，之后每次同步成功后重试，
    ///   [`SyncReport::old_spaces_open`] 告诉应用还剩几个。本机在旧空间被撤销了时，换一个新的设备 id 注册后再关。
    pub fn rotate(&mut self) -> Result<Rotation> {
        let mut old_closed = false;
        match self.sync() {
            Ok(_) => {}
            Err(SyncError::SpaceClosed) => old_closed = true,
            Err(
                e @ (SyncError::Revoked
                | SyncError::Unauthorized
                | SyncError::Quota
                | SyncError::ClockAhead
                | SyncError::ServerRewound),
            ) => {
                log::warn!("rotating the sync key although the old space could not be synced: {e}")
            }
            Err(e) => return Err(e),
        }
        let old = self.session.take().ok_or(SyncError::NotConfigured)?;
        if !old_closed {
            let closer = random_id();
            let info = crypto::seal_device(
                &old.keys,
                &closer,
                &DeviceInfo {
                    name: old.account.device_name.clone(),
                    platform: old.account.platform.clone(),
                },
            );
            self.state.execute(
                "INSERT OR REPLACE INTO old_spaces (space, server, auth, device, closer, closer_info, added_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    old.keys.space_hex(),
                    old.account.server,
                    old.keys.auth_token(),
                    hex(&old.device),
                    hex(&closer),
                    b64(&info),
                    self.now()
                ],
            )?;
        }
        let mut account = old.account.clone();
        account.key = SyncKey::generate();
        if let Err(e) = self.set_account(account.clone()) {
            self.state.execute(
                "DELETE FROM old_spaces WHERE space = ?1",
                [old.keys.space_hex()],
            )?;
            self.session = Some(old);
            return Err(e);
        }
        Ok(match self.sync() {
            Ok(report) => Rotation {
                pairing: account.pairing(),
                old_space_closed: report.old_spaces_open == 0,
                report: Some(report),
                error: None,
            },
            Err(e) => Rotation {
                pairing: account.pairing(),
                report: None,
                error: Some(e),
                old_space_closed: old_closed,
            },
        })
    }

    /// 关掉换密钥后留下的旧空间，返回还剩几个没关掉。
    ///
    /// - 关掉了、已经是关的（410）、凭证不认（401：空间不存在）→ 算关掉了；
    /// - 本机在旧空间被撤销了 / 没注册（403）→ 用预先准备的新设备 id 注册一次再关；设备满了关不掉，留着；
    /// - 网络、5xx、429 → 留着下次再试。
    fn close_old_spaces(&mut self) -> Result<u32> {
        let rows: Vec<(String, String, String, String, String, String)> = self
            .state
            .prepare("SELECT space, server, auth, device, closer, closer_info FROM old_spaces")?
            .query_map([], |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                ))
            })?
            .collect::<rusqlite::Result<_>>()?;
        let gone = |e: &ApiError| {
            matches!(
                e.code(),
                Some(code::SPACE_CLOSED) | Some(code::UNAUTHORIZED)
            )
        };
        let mut open = 0;
        for (space, server, auth, device, closer, closer_info) in rows {
            let api = Api::new(&server, self.raw.clone(), &space, &auth, &device);
            let done = match api.delete_space() {
                Ok(_) => true,
                Err(e) if gone(&e) => true,
                Err(e)
                    if matches!(
                        e.code(),
                        Some(code::DEVICE_REVOKED) | Some(code::DEVICE_UNKNOWN)
                    ) =>
                {
                    let api = Api::new(&server, self.raw.clone(), &space, &auth, &closer);
                    let info = unb64(&closer_info).unwrap_or_default();
                    match api.register(&info).and_then(|_| api.delete_space()) {
                        Ok(_) => true,
                        Err(e) if gone(&e) => true,
                        Err(e) => {
                            log::warn!("could not close the old sync space yet: {e}");
                            false
                        }
                    }
                }
                Err(e) => {
                    log::warn!("could not close the old sync space yet: {e}");
                    false
                }
            };
            if done {
                self.state
                    .execute("DELETE FROM old_spaces WHERE space = ?1", [&space])?;
            } else {
                open += 1;
            }
        }
        Ok(open)
    }

    /// 退出同步。`wipe_server`：清空并关闭服务端的同步空间（所有设备都会停止同步）。
    /// 本机数据不动；两个库里的同步触发器删掉（见 [`crate::local::uninstall`]）。
    pub fn leave(&mut self, wipe_server: bool) -> Result<()> {
        if wipe_server {
            match self.session()?.api.delete_space() {
                Ok(_) => {}
                Err(e) if e.code() == Some(code::SPACE_CLOSED) => {}
                Err(e) => return Err(e.into()),
            }
        }
        // 换密钥后还没关掉的旧空间：最后再试一次（之后不再有同步来重试）
        if let Ok(n) = self.close_old_spaces() {
            if n > 0 {
                log::warn!("left sync with {n} old sync space(s) still open on the server");
            }
        }
        // 删掉触发器：停止同步后本机写库不再记任何东西（再加入时 `enable` 会建回来）
        for db in &self.dbs {
            db.uninstall()?;
        }
        self.state.execute_batch(
            "DELETE FROM pending; DELETE FROM docs; DELETE FROM old_spaces;
             DELETE FROM state WHERE key IN ('space', 'device', 'cursor', 'anchor', 'registered', 'last_sync', 'last_rewind');",
        )?;
        self.session = None;
        self.limits = None;
        self.server_time = None;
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
