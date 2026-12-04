//! 同步：`spext-sync` 的引擎原样用，HTTP 交给 Swift（`URLSession`）。设计见 docs/m6.md「同步」。
//!
//! - [`SyncClient`] 包一个 `spext_sync::Engine`（锁里）。方法和桌面端一样：`status`、`set_account`、
//!   `preview_join`、`join`、`sync`、`devices`、`revoke`、`rotate`、`leave`、`server_status`；`cancel` 可以从别的线程调。
//!   网络方法会阻塞到请求结束，**不要在主线程调**。同一时间只有一个方法在跑（锁），`cancel` 不拿锁。
//! - 密钥：Rust 只生成、编解码、派生空间 id；**存在 iOS 钥匙串里由 Swift 管**，`SyncAccount.key_code` 以同步码传进来。
//! - HTTP：Swift 实现 [`HttpTransport`]（Swift 包里有现成的 `URLSessionTransport`）。Rust 在交给它之前先检查地址
//!   （只收 https，回环地址例外），实现方必须**不跟重定向**、响应体不超过 64 MB。
//! - 模式和提示词（不在 SQLite 里的设置）：Swift 实现 [`SyncDocStore`]，没有时传 `nil`，只同步两个库。

use spext_sync::docs::DocProvider;
use spext_sync::hlc::SystemClock;
use spext_sync::transport::{check_server, RawClient, RawRequest, RawResponse, MAX_RESPONSE};
use spext_sync::{
    Account, Engine, JoinOptions, Pairing, Paths, Progress, SyncError as EngineError, SyncKey,
};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

// ---------------------------------------------------------------------------
// 错误
// ---------------------------------------------------------------------------

/// 同步失败。和桌面端的 `SyncError` 一一对应；Swift 侧有 `code`、`isTransient`（扩展里）。
/// 不是暂时性的错误（除 `Network`、暂时性的 `Server`、`Db` 以外）要停掉自动同步、告诉用户。
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Error)]
pub enum SyncError {
    /// 还没配置同步（没 `set_account` / `join`）
    NotConfigured,
    /// 服务端不认这个同步密钥
    Unauthorized,
    /// 这台设备被移出了同步
    Revoked,
    /// 同步空间关了（换了密钥或被清空）
    SpaceClosed,
    /// 服务端要邀请码
    InviteRequired,
    /// 服务端存储配额满了
    Quota,
    /// 服务端不支持我们的协议版本
    ProtocolUnsupported { server_versions: Vec<u32> },
    /// 调了 `cancel`
    Cancelled,
    /// 网络层失败（连不上、超时），过一会儿重试
    Network { message: String },
    /// 服务端回了错误。`transient`：限流、5xx，过一会儿重试；`retry_after_secs`：服务端建议等多久
    Server {
        status: u16,
        code: String,
        message: String,
        transient: bool,
        retry_after_secs: Option<u64>,
    },
    /// 服务端的响应看不懂
    BadResponse { message: String },
    /// 本地数据库出错（暂时性：别的进程锁着、磁盘满……）
    Db { message: String },
    /// 读写模式 / 提示词出错（[`SyncDocStore`] 报的）
    Docs { message: String },
    /// 服务器地址不安全或不合法（不是 https://）
    BadServer { message: String },
    /// 本机时钟比服务器快了一天以上
    ClockAhead,
    /// 服务器不能再建同步空间了
    ServerFull,
    /// 服务端反复丢数据，自动重传已暂停
    ServerRewound,
    /// 同步码或配对链接不对（抄错了、格式不认识）
    InvalidKey { message: String },
}

impl std::fmt::Display for SyncError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for SyncError {}

impl From<EngineError> for SyncError {
    fn from(e: EngineError) -> Self {
        use spext_sync::transport::ApiError;
        match e {
            EngineError::NotConfigured => Self::NotConfigured,
            EngineError::Unauthorized => Self::Unauthorized,
            EngineError::Revoked => Self::Revoked,
            EngineError::SpaceClosed => Self::SpaceClosed,
            EngineError::InviteRequired => Self::InviteRequired,
            EngineError::Quota => Self::Quota,
            EngineError::ProtocolUnsupported(v) => Self::ProtocolUnsupported { server_versions: v },
            EngineError::Cancelled => Self::Cancelled,
            EngineError::Api(ApiError::Network(message)) => Self::Network { message },
            EngineError::Api(e @ ApiError::Status { .. }) => {
                let transient = e.is_transient();
                match e {
                    ApiError::Status {
                        status,
                        code,
                        message,
                        retry_after,
                    } => Self::Server {
                        status,
                        code,
                        message,
                        transient,
                        retry_after_secs: retry_after,
                    },
                    _ => unreachable_server(),
                }
            }
            EngineError::Api(ApiError::Decode(message)) => Self::BadResponse { message },
            EngineError::Db(message) => Self::Db { message },
            EngineError::Docs(message) => Self::Docs { message },
            EngineError::BadServer(message) => Self::BadServer { message },
            EngineError::ClockAhead => Self::ClockAhead,
            EngineError::ServerFull => Self::ServerFull,
            EngineError::ServerRewound => Self::ServerRewound,
        }
    }
}

/// 上面的 `match` 已经保证是 `Status`；不用 `unreachable!`，免得 FFI 边界上 panic。
fn unreachable_server() -> SyncError {
    SyncError::BadResponse {
        message: "unexpected error shape".into(),
    }
}

impl From<spext_sync::key::KeyError> for SyncError {
    fn from(e: spext_sync::key::KeyError) -> Self {
        match e {
            spext_sync::key::KeyError::Server(message) => Self::BadServer { message },
            other => Self::InvalidKey {
                message: other.to_string(),
            },
        }
    }
}

type Result<T> = std::result::Result<T, SyncError>;

// ---------------------------------------------------------------------------
// 密钥和配对
// ---------------------------------------------------------------------------

/// 新的同步密钥，返回同步码（`SPEXT1-…`）。存进钥匙串的就是它。
#[uniffi::export]
pub fn generate_sync_key() -> String {
    SyncKey::generate().to_code()
}

/// 配对信息：服务端地址 + 同步码。
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SyncPairing {
    pub server: String,
    pub key_code: String,
    /// 二维码和「粘贴一行」用的配对链接：`spext://sync/join?v=1&s=<服务端>&k=<同步码>`
    pub link: String,
    /// 这把密钥派生出的同步空间 id（十六进制）：「用同步码恢复」时核对是不是同一个空间
    pub space_id: String,
}

fn pairing_of(p: &Pairing) -> SyncPairing {
    SyncPairing {
        server: p.server.clone(),
        key_code: p.key.to_code(),
        link: p.to_link(),
        space_id: p.key.derive().space_hex(),
    }
}

/// 解析扫到或粘贴的配对链接 / 同步码。只有同步码时用 `default_server`。
/// 解析成功不等于可以加入：先 `preview_join` 给用户看清楚要连到哪里，确认后再 `join`。
#[uniffi::export]
pub fn parse_pairing(
    text: String,
    default_server: Option<String>,
    allow_insecure_http: bool,
) -> Result<SyncPairing> {
    let p = Pairing::parse_with(&text, default_server.as_deref(), allow_insecure_http)?;
    Ok(pairing_of(&p))
}

/// 由服务端地址和同步码拼出配对信息（显示二维码用）。
#[uniffi::export]
pub fn make_pairing(server: String, key_code: String) -> Result<SyncPairing> {
    let key = SyncKey::from_code(&key_code)?;
    Ok(pairing_of(&Pairing { server, key }))
}

/// 服务器地址检查的结果。
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ServerCheck {
    pub host: String,
    pub secure: bool,
    pub loopback: bool,
}

/// 检查服务器的基础地址：只收 `https://`（回环地址、或 `allow_insecure_http` 时例外）。
#[uniffi::export]
pub fn check_sync_server(url: String, allow_insecure_http: bool) -> Result<ServerCheck> {
    let s = check_server(&url, allow_insecure_http)
        .map_err(|message| SyncError::BadServer { message })?;
    Ok(ServerCheck {
        host: s.host,
        secure: s.secure,
        loopback: s.loopback,
    })
}

// ---------------------------------------------------------------------------
// HTTP 回调
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct HttpHeader {
    pub name: String,
    pub value: String,
}

/// 一个要发的请求。`url` 已经拼好（服务端基础地址 + 路径和查询串），地址已经检查过。
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct HttpRequest {
    /// `GET` / `PUT` / `POST` / `DELETE`
    pub method: String,
    pub url: String,
    pub headers: Vec<HttpHeader>,
    /// 有请求体时 `Content-Type: application/json`
    pub body: Option<Vec<u8>>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct HttpResponse {
    pub status: u16,
    /// `Retry-After` 头（秒）
    pub retry_after_secs: Option<u64>,
    pub body: Vec<u8>,
}

/// 网络层失败（连不上、超时、读到一半断了）。这时服务端可能处理了也可能没有，引擎会按幂等的方式重试。
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Error)]
pub enum TransportError {
    Failed { message: String },
}

impl std::fmt::Display for TransportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Failed { message } => write!(f, "{message}"),
        }
    }
}

impl std::error::Error for TransportError {}

impl From<uniffi::UnexpectedUniFFICallbackError> for TransportError {
    fn from(e: uniffi::UnexpectedUniFFICallbackError) -> Self {
        Self::Failed { message: e.reason }
    }
}

/// Swift 实现：同步地发一个请求、等它回来（引擎在调用它的线程上阻塞）。
/// 要求：**不跟重定向**（3xx 原样返回）、响应体超过 64 MB 就报错、HTTP 错误码不算失败（原样返回）。
#[uniffi::export(with_foreign)]
pub trait HttpTransport: Send + Sync {
    fn send(&self, request: HttpRequest) -> std::result::Result<HttpResponse, TransportError>;
}

/// 把 Swift 的 [`HttpTransport`] 接成引擎要的 `RawClient`，并补上 `UreqClient` 做的检查。
struct ForeignClient {
    transport: Arc<dyn HttpTransport>,
    allow_insecure_http: bool,
}

impl RawClient for ForeignClient {
    fn send(&self, base: &str, req: &RawRequest) -> std::result::Result<RawResponse, String> {
        let base = base.trim_end_matches('/');
        check_server(base, self.allow_insecure_http)?;
        let resp = self
            .transport
            .send(HttpRequest {
                method: req.method.to_string(),
                url: format!("{base}{}", req.path),
                headers: req
                    .headers
                    .iter()
                    .map(|(name, value)| HttpHeader {
                        name: name.clone(),
                        value: value.clone(),
                    })
                    .collect(),
                body: req.body.clone(),
            })
            .map_err(|e| e.to_string())?;
        if resp.body.len() as u64 > MAX_RESPONSE {
            return Err("response too large".into());
        }
        Ok(RawResponse {
            status: resp.status,
            retry_after: resp.retry_after_secs,
            body: resp.body,
        })
    }
}

// ---------------------------------------------------------------------------
// 模式和提示词（可选）
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SyncDoc {
    pub key: String,
    /// 只含要同步的字段的 JSON 对象
    pub json: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Error)]
pub enum DocStoreError {
    Failed { message: String },
}

impl std::fmt::Display for DocStoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Failed { message } => write!(f, "{message}"),
        }
    }
}

impl std::error::Error for DocStoreError {}

impl From<uniffi::UnexpectedUniFFICallbackError> for DocStoreError {
    fn from(e: uniffi::UnexpectedUniFFICallbackError) -> Self {
        Self::Failed { message: e.reason }
    }
}

/// 模式（`mode`）、提示词（`prompt`）这类「一条 JSON」的设置，由 Swift 读写。字段和桌面端一样（见 docs/m5.md）。
#[uniffi::export(with_foreign)]
pub trait SyncDocStore: Send + Sync {
    /// 管哪些集合：`mode`、`prompt` 的子集
    fn collections(&self) -> Vec<String>;
    fn list(&self, collection: String) -> std::result::Result<Vec<SyncDoc>, DocStoreError>;
    /// 写入一条远端来的（保留本机那些不同步的字段）
    fn put(
        &self,
        collection: String,
        key: String,
        json: String,
    ) -> std::result::Result<(), DocStoreError>;
    fn remove(&self, collection: String, key: String) -> std::result::Result<(), DocStoreError>;
}

/// 引擎认识的文档集合（`DocProvider::collections` 要 `'static` 的名字）。
const DOC_COLLECTIONS: &[&str] = &["mode", "prompt"];

struct ForeignDocs(Arc<dyn SyncDocStore>);

impl DocProvider for ForeignDocs {
    fn collections(&self) -> Vec<&'static str> {
        let want = self.0.collections();
        DOC_COLLECTIONS
            .iter()
            .copied()
            .filter(|c| want.iter().any(|w| w == c))
            .collect()
    }

    fn list(&self, coll: &str) -> std::result::Result<Vec<(String, serde_json::Value)>, String> {
        self.0
            .list(coll.to_string())
            .map_err(|e| e.to_string())?
            .into_iter()
            .map(|d| {
                serde_json::from_str(&d.json)
                    .map(|v| (d.key, v))
                    .map_err(|e| e.to_string())
            })
            .collect()
    }

    fn put(
        &mut self,
        coll: &str,
        key: &str,
        value: &serde_json::Value,
    ) -> std::result::Result<(), String> {
        self.0
            .put(coll.to_string(), key.to_string(), value.to_string())
            .map_err(|e| e.to_string())
    }

    fn remove(&mut self, coll: &str, key: &str) -> std::result::Result<(), String> {
        self.0
            .remove(coll.to_string(), key.to_string())
            .map_err(|e| e.to_string())
    }
}

// ---------------------------------------------------------------------------
// 进度
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum SyncProgress {
    Pulling { cursor: u64, head: u64 },
    Pushing { done: u64, remaining: u64 },
}

/// 同步进度（在同步的线程上回调，Swift 要自己切到主线程更新界面）。
#[uniffi::export(with_foreign)]
pub trait SyncProgressListener: Send + Sync {
    fn on_progress(&self, progress: SyncProgress);
}

// ---------------------------------------------------------------------------
// 结果
// ---------------------------------------------------------------------------

/// 账户：服务端地址 + 同步码（从钥匙串读出来的）+ 设备名和平台（`ios`）。
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SyncAccount {
    pub server: String,
    pub key_code: String,
    pub invite: Option<String>,
    pub device_name: String,
    pub platform: String,
}

impl SyncAccount {
    fn to_engine(&self) -> Result<Account> {
        Ok(Account {
            server: self.server.clone(),
            key: SyncKey::from_code(&self.key_code)?,
            invite: self.invite.clone(),
            device_name: self.device_name.clone(),
            platform: self.platform.clone(),
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SyncStatus {
    pub configured: bool,
    pub space: String,
    pub device: String,
    pub cursor: u64,
    pub pending_push: u64,
    pub pending_pull: u64,
    pub last_sync_ms: Option<i64>,
}

/// 加入前给用户看的。
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct JoinPreview {
    pub server: String,
    /// 要连到的主机名
    pub host: String,
    /// `https://`
    pub secure: bool,
    /// 和现在配置的是同一个同步空间
    pub same_space: bool,
    /// 本机有多少条会上传
    pub local_records: u64,
}

/// 一次同步的结果。
#[derive(Debug, Clone, Default, PartialEq, Eq, uniffi::Record)]
pub struct SyncReport {
    pub pulled: u64,
    pub applied: u64,
    pub kept_local: u64,
    pub deferred: u64,
    pub rejected: u64,
    pub failed: u64,
    pub quarantined: u64,
    pub pushed: u64,
    pub duplicates: u64,
    pub stale: u64,
    pub too_large: u64,
    /// 这次被别的设备改了的集合：`term`、`pair*` 变了词库索引会自动重建（`Lexicon` 看 data_version），
    /// `entry*` 变了刷新历史页，`mode`、`prompt` 变了刷新设置
    pub changed: Vec<String>,
    /// 别的设备删了的历史条目的录音文件名（iOS 不存录音，可以忽略）
    pub removed_files: Vec<String>,
    pub rewound: bool,
    /// 本机和服务器的时钟差（毫秒），超过 5 分钟提示用户校时
    pub clock_skew_ms: i64,
    pub old_spaces_open: u32,
    pub bytes_up: u64,
    pub bytes_down: u64,
    pub requests: u64,
    pub head: u64,
}

impl From<spext_sync::SyncReport> for SyncReport {
    fn from(r: spext_sync::SyncReport) -> Self {
        Self {
            pulled: r.pulled,
            applied: r.applied,
            kept_local: r.kept_local,
            deferred: r.deferred,
            rejected: r.rejected,
            failed: r.failed,
            quarantined: r.quarantined,
            pushed: r.pushed,
            duplicates: r.duplicates,
            stale: r.stale,
            too_large: r.too_large,
            changed: r.changed.into_iter().collect(),
            removed_files: r.removed_files,
            rewound: r.rewound,
            clock_skew_ms: r.clock_skew_ms,
            old_spaces_open: r.old_spaces_open,
            bytes_up: r.bytes_up,
            bytes_down: r.bytes_down,
            requests: r.requests,
            head: r.head,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SyncDevice {
    pub id: String,
    /// 设备信息解开了、是同一把密钥写的
    pub verified: bool,
    pub name: String,
    pub platform: String,
    pub created_at: i64,
    pub last_seen: i64,
    pub revoked: bool,
    pub this_device: bool,
}

/// 换密钥的结果：新的配对信息（存进钥匙串、给别的设备扫）、新空间这次同步的结果或错误、旧空间关掉没有。
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SyncRotation {
    pub pairing: SyncPairing,
    pub report: Option<SyncReport>,
    pub error: Option<SyncError>,
    pub old_space_closed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SyncSpaceStatus {
    pub head: u64,
    pub records: u64,
    pub tombstones: u64,
    pub bytes: u64,
    pub devices: u32,
    pub quota_bytes: u64,
    pub quota_records: u64,
    pub server_time: i64,
}

// ---------------------------------------------------------------------------
// 客户端
// ---------------------------------------------------------------------------

/// 同步客户端。见模块说明。
#[derive(uniffi::Object)]
pub struct SyncClient {
    engine: Mutex<Engine>,
    cancel: Arc<AtomicBool>,
}

impl SyncClient {
    fn lock(&self) -> MutexGuard<'_, Engine> {
        self.engine.lock().unwrap_or_else(|p| p.into_inner())
    }
}

#[uniffi::export]
impl SyncClient {
    /// 打开引擎：建 `state_path`（同步自己的状态库），在两个库里建同步表和触发器（同步没开时触发器什么都不记）。
    /// 一般只在主应用里开；键盘不开（它写库时触发器照样记下改动，主应用下次同步时推出去）。
    #[uniffi::constructor]
    pub fn open(
        history_path: Option<String>,
        lexicon_path: Option<String>,
        state_path: String,
        transport: Arc<dyn HttpTransport>,
        docs: Option<Arc<dyn SyncDocStore>>,
        allow_insecure_http: bool,
    ) -> Result<Arc<Self>> {
        let paths = Paths {
            history: history_path.map(PathBuf::from),
            lexicon: lexicon_path.map(PathBuf::from),
            state: PathBuf::from(state_path),
        };
        let raw = Arc::new(ForeignClient {
            transport,
            allow_insecure_http,
        });
        let docs: Option<Box<dyn DocProvider>> =
            docs.map(|d| Box::new(ForeignDocs(d)) as Box<dyn DocProvider>);
        let mut engine = Engine::open(&paths, raw, Arc::new(SystemClock), docs)?;
        engine.options.allow_insecure_http = allow_insecure_http;
        let cancel = engine.cancel_flag();
        Ok(Arc::new(Self {
            engine: Mutex::new(engine),
            cancel,
        }))
    }

    /// 收进度回调（传 `nil` 取消）。
    pub fn set_progress_listener(&self, listener: Option<Arc<dyn SyncProgressListener>>) {
        let mut e = self.lock();
        match listener {
            Some(l) => e.on_progress(move |p| {
                l.on_progress(match p {
                    Progress::Pulling { cursor, head } => SyncProgress::Pulling { cursor, head },
                    Progress::Pushing { done, remaining } => {
                        SyncProgress::Pushing { done, remaining }
                    }
                })
            }),
            None => e.on_progress(|_| {}),
        }
    }

    /// 让正在跑的同步在下一页 / 下一批之间停下（返回 `Cancelled`），已经完成的部分保留。任何线程都能调，不阻塞。
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::SeqCst);
    }

    pub fn status(&self) -> Result<SyncStatus> {
        let s = self.lock().status()?;
        Ok(SyncStatus {
            configured: s.configured,
            space: s.space,
            device: s.device,
            cursor: s.cursor,
            pending_push: s.pending_push,
            pending_pull: s.pending_pull,
            last_sync_ms: s.last_sync_ms,
        })
    }

    /// 已经配好的账户（启动时从钥匙串读出密钥后调）。返回是不是换了空间。不联网。
    pub fn set_account(&self, account: SyncAccount) -> Result<bool> {
        let a = account.to_engine()?;
        Ok(self.lock().set_account(a)?)
    }

    /// 加入前的预览：要连到哪里、是不是 HTTPS、本机有多少条会上传。不联网（地址不合规时报 `BadServer`）。
    pub fn preview_join(&self, account: SyncAccount) -> Result<JoinPreview> {
        let a = account.to_engine()?;
        let p = self.lock().preview_join(&a)?;
        Ok(JoinPreview {
            server: p.server,
            host: p.host,
            secure: p.secure,
            same_space: p.same_space,
            local_records: p.local_records,
        })
    }

    /// 开始同步（新建：自己 `generate_sync_key`）或加入（扫码、粘贴）。`upload_existing`：把本机已有的数据也传上去。
    /// 返回是不是换了空间。之后调 `sync`。
    pub fn join(&self, account: SyncAccount, upload_existing: bool) -> Result<bool> {
        let a = account.to_engine()?;
        Ok(self.lock().join(a, JoinOptions { upload_existing })?)
    }

    /// 加入时没选上传、后来又要传本机已有的数据。
    pub fn upload_existing(&self) -> Result<()> {
        Ok(self.lock().upload_existing()?)
    }

    /// 同步一次：拉到最新 → 推本地改动。阻塞。
    pub fn sync(&self) -> Result<SyncReport> {
        Ok(self.lock().sync()?.into())
    }

    pub fn devices(&self) -> Result<Vec<SyncDevice>> {
        Ok(self
            .lock()
            .devices()?
            .into_iter()
            .map(|d| SyncDevice {
                id: d.id,
                verified: d.verified,
                name: d.name,
                platform: d.platform,
                created_at: d.created_at,
                last_seen: d.last_seen,
                revoked: d.revoked,
                this_device: d.this_device,
            })
            .collect())
    }

    /// 把一台设备移出同步。
    pub fn revoke(&self, device_id: String) -> Result<()> {
        Ok(self.lock().revoke(&device_id)?)
    }

    /// 换密钥（怀疑同步码泄露时）。新的同步码要存进钥匙串，别的设备要重新扫。
    pub fn rotate(&self) -> Result<SyncRotation> {
        let r = self.lock().rotate()?;
        Ok(SyncRotation {
            pairing: pairing_of(&r.pairing),
            report: r.report.map(SyncReport::from),
            error: r.error.map(SyncError::from),
            old_space_closed: r.old_space_closed,
        })
    }

    /// 停止同步。`wipe_server`：清空并关闭服务端的同步空间（所有设备都会停）。本机数据不动，触发器删掉。
    /// 之后 Swift 删掉钥匙串里的密钥。
    pub fn leave(&self, wipe_server: bool) -> Result<()> {
        Ok(self.lock().leave(wipe_server)?)
    }

    /// 预览后取消加入（或者从没加入）：删掉两个库里的同步触发器，库里只剩空的同步表。
    pub fn uninstall_triggers(
        &self,
        history_path: Option<String>,
        lexicon_path: Option<String>,
    ) -> Result<()> {
        for p in [history_path, lexicon_path].into_iter().flatten() {
            let conn = rusqlite::Connection::open(p).map_err(|e| SyncError::Db {
                message: e.to_string(),
            })?;
            spext_sync::hooks::uninstall(&conn).map_err(|e| SyncError::Db {
                message: e.to_string(),
            })?;
        }
        Ok(())
    }

    /// 服务端的用量（设置页）。
    pub fn server_status(&self) -> Result<SyncSpaceStatus> {
        let s = self.lock().server_status()?;
        Ok(SyncSpaceStatus {
            head: s.head,
            records: s.records,
            tombstones: s.tombstones,
            bytes: s.bytes,
            devices: s.devices,
            quota_bytes: s.quota_bytes,
            quota_records: s.quota_records,
            server_time: s.server_time,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_and_pairing_round_trip() {
        let code = generate_sync_key();
        assert!(code.starts_with("SPEXT1-"));
        let p = make_pairing("https://sync.example.com".into(), code.clone()).unwrap();
        let back = parse_pairing(p.link.clone(), None, false).unwrap();
        assert_eq!(back, p);
        // 只有同步码时用默认服务器
        let only = parse_pairing(code.clone(), Some("https://a.example".into()), false).unwrap();
        assert_eq!(only.server, "https://a.example");
        assert_eq!(only.space_id, p.space_id);
        assert!(matches!(
            parse_pairing(
                "SPEXT1-XXXX".into(),
                Some("https://a.example".into()),
                false
            ),
            Err(SyncError::InvalidKey { .. })
        ));
        assert!(matches!(
            parse_pairing(code, Some("http://example.com".into()), false),
            Err(SyncError::BadServer { .. })
        ));
        assert!(
            check_sync_server("http://127.0.0.1:9".into(), false)
                .unwrap()
                .loopback
        );
    }

    struct Refuse;
    impl HttpTransport for Refuse {
        fn send(&self, _r: HttpRequest) -> std::result::Result<HttpResponse, TransportError> {
            Err(TransportError::Failed {
                message: "offline".into(),
            })
        }
    }

    #[test]
    fn the_client_checks_the_address_before_the_callback() {
        let c = ForeignClient {
            transport: Arc::new(Refuse),
            allow_insecure_http: false,
        };
        let req = RawRequest {
            method: "GET",
            path: "/v1/info".into(),
            headers: vec![],
            body: None,
        };
        assert!(c
            .send("http://example.com", &req)
            .unwrap_err()
            .contains("https"));
        assert_eq!(c.send("https://example.com", &req).unwrap_err(), "offline");
    }
}
