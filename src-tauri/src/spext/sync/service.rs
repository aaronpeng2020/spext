//! 后台同步线程（M5 工作包 2，设计见 docs/m5.md「工作包 2」）。
//!
//! 引擎（`spext_sync::Engine`）不是 `Sync`，只在这一个线程上用；界面的命令通过通道发过来，做完回复。
//! 对应用的依赖都在 [`Host`] 里（读写设置、刷新缓存、发通知），这里**不持有 `AppHandle`**，集成测试直接起它。
//!
//! 什么时候同步：启动后、本地有改动（每次醒来看待推送条数，最多晚一个 `tick`）、定时、手动、睡眠唤醒（两次醒来之间
//! 墙钟跳过了很久）；暂时性错误按 `Backoff` 退避重试、不打扰用户；永久性错误停掉自动同步、报一次通知，等用户处理。

use super::secret::{SecretError, SecretStore};
use super::settings::SyncSettings;
use rusqlite::{Connection, OpenFlags, OptionalExtension};
use serde::Serialize;
use specta::Type;
use spext_sync::backoff::Backoff;
use spext_sync::docs::DocProvider;
use spext_sync::hlc::SystemClock;
use spext_sync::transport::{ApiError, UreqClient};
use spext_sync::{
    Account, DeviceView, Engine, JoinOptions, Pairing, Paths, Progress, SyncError, SyncKey,
    SyncReport,
};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

/// 本机和服务器的时间差超过这么多提示校时。
pub const CLOCK_SKEW_WARN_MS: i64 = 5 * 60 * 1000;

#[derive(Debug, Clone)]
pub struct Config {
    pub history_db: PathBuf,
    pub spext_db: PathBuf,
    /// 引擎自己的状态库（游标、设备 id、待处理）
    pub state_db: PathBuf,
    /// 录音目录（别的设备删了的历史，删本机的录音）
    pub recordings: PathBuf,
    /// 设备列表里的平台名
    pub platform: String,
    /// 多久醒一次看有没有改动
    pub tick: Duration,
    /// 没有改动时多久同步一次（拉别的设备的改动）
    pub periodic: Duration,
    /// 启动后多久第一次同步
    pub startup_delay: Duration,
    /// 有改动的信号之后等多久再同步（合并一连串改动）
    pub debounce: Duration,
    pub http_timeout: Duration,
}

impl Config {
    pub fn new(data_dir: &Path) -> Self {
        Self {
            history_db: data_dir.join("history.db"),
            spext_db: data_dir.join("spext.db"),
            state_db: data_dir.join("sync.db"),
            recordings: data_dir.join("recordings"),
            platform: std::env::consts::OS.to_string(),
            tick: Duration::from_secs(10),
            periodic: Duration::from_secs(5 * 60),
            startup_delay: Duration::from_secs(3),
            debounce: Duration::from_secs(2),
            http_timeout: Duration::from_secs(60),
        }
    }
}

/// 应用这边：设置文件、缓存、界面、通知。
pub trait Host: Send + Sync + 'static {
    fn load_settings(&self) -> SyncSettings;
    fn save_settings(&self, settings: &SyncSettings);
    /// 模式和提示词（每次打开引擎时要一个新的）
    fn docs(&self) -> Option<Box<dyn DocProvider>>;
    /// 别的设备的改动合并进来了（集合名）：刷新词库索引、联想检索、历史页、模式
    fn applied(&self, changed: &BTreeSet<String>);
    /// 状态变了（给界面）
    fn status(&self, view: &SyncView);
    /// 自动同步因为永久性错误停下了（`Some(错误码)`）/ 恢复了（`None`）
    fn alert(&self, stopped: Option<&str>);
}

// ---------------------------------------------------------------------------
// 给界面的数据
// ---------------------------------------------------------------------------

#[derive(Serialize, Debug, Clone, PartialEq, Eq, Type)]
pub struct SyncErrorView {
    /// 错误码（界面按它选文案），见 [`error_code`]
    pub code: String,
    /// 过一会儿会自动重试
    pub transient: bool,
    /// 给诊断看的原始说明（英文，不含密钥）
    pub detail: Option<String>,
}

impl SyncErrorView {
    fn new(code: &str, detail: Option<String>) -> Self {
        Self {
            code: code.into(),
            transient: false,
            detail,
        }
    }
}

#[derive(Serialize, Debug, Clone, Default, PartialEq, Eq, Type)]
pub struct ReportView {
    pub at_ms: i64,
    pub pulled: u32,
    pub applied: u32,
    pub pushed: u32,
    pub deferred: u32,
    pub rejected: u32,
    pub failed: u32,
    pub quarantined: u32,
    pub too_large: u32,
    pub removed_files: u32,
    pub bytes_up: u32,
    pub bytes_down: u32,
}

#[derive(Serialize, Debug, Clone, PartialEq, Eq, Type)]
pub struct ProgressView {
    /// `pull` / `push`
    pub phase: String,
    pub done: u32,
    pub total: u32,
}

#[derive(Serialize, Debug, Clone, Default, PartialEq, Eq, Type)]
pub struct SyncView {
    /// `off` 没开 / `idle` 开着 / `syncing` 正在同步 / `retrying` 上次失败了、会自动重试 /
    /// `stopped` 遇到要用户处理的错误、自动同步停了 / `key_unavailable` 读不到钥匙串里的同步密钥
    pub state: String,
    pub server: String,
    pub host: String,
    pub secure: bool,
    pub device_name: String,
    pub last_sync_ms: Option<i64>,
    pub pending_push: u32,
    pub error: Option<SyncErrorView>,
    /// 本机减服务器的时间（毫秒）
    pub clock_skew_ms: i64,
    /// 换密钥后还没关掉的旧同步空间
    pub old_spaces_open: u32,
    pub upload_pending: bool,
    pub allow_insecure_http: bool,
    pub progress: Option<ProgressView>,
    pub last_report: Option<ReportView>,
    /// 本机在同步空间里的设备 id（不是秘密；历史页判断「来自别的设备」用）
    pub device_id: String,
}

#[derive(Serialize, Debug, Clone, PartialEq, Eq, Type)]
pub struct JoinPreviewView {
    pub server: String,
    pub host: String,
    pub secure: bool,
    /// 本机已经在这个同步空间里了
    pub same_space: bool,
    /// 本机有多少条记录会上传并合并
    pub local_records: u32,
}

#[derive(Serialize, Debug, Clone, PartialEq, Eq, Type)]
pub struct PairingView {
    /// 配对链接（二维码里就是它）
    pub link: String,
    /// 同步码（不能扫码时手输，和服务器地址一起）
    pub code: String,
    pub server: String,
    /// 二维码（SVG，本机生成）
    pub qr_svg: String,
}

#[derive(Serialize, Debug, Clone, PartialEq, Eq, Type)]
pub struct DeviceItem {
    pub id: String,
    pub verified: bool,
    pub name: String,
    pub platform: String,
    pub last_seen_ms: i64,
    pub revoked: bool,
    pub this_device: bool,
}

#[derive(Serialize, Debug, Clone, PartialEq, Eq, Type)]
pub struct RotationView {
    pub pairing: PairingView,
    /// 旧的同步空间已经清空并关掉了（为假时丢失的设备还能读到旧数据，之后每次同步重试）
    pub old_space_closed: bool,
    /// 新空间还没推完（之后自动接着推）
    pub error: Option<SyncErrorView>,
}

#[derive(Serialize, Debug, Clone, Default, PartialEq, Eq, Type)]
pub struct CollectionStat {
    pub coll: String,
    /// 本机有同步记录的条数（含删除标记）
    pub synced: u32,
    pub deleted: u32,
    /// 本机忘掉的（按保留期清理掉的历史、本机清除的联想）
    pub forgotten: u32,
    pub pending_push: u32,
}

#[derive(Serialize, Debug, Clone, Default, PartialEq, Eq, Type)]
pub struct DiagnosticsView {
    pub collections: Vec<CollectionStat>,
    /// 待处理的远端记录，按种类（`wait` 等父记录、`failed` 写不进本地库、`future` 版本超前、`unknown`、`blob`）
    pub pending: Vec<(String, u32)>,
    /// 最近的错误（时间、错误码、说明），新的在前
    pub recent_errors: Vec<(i64, String, String)>,
}

pub enum Request {
    Status,
    Start {
        server: String,
        invite: Option<String>,
        device_name: String,
    },
    PreviewJoin {
        text: String,
        server: Option<String>,
        device_name: String,
    },
    ConfirmJoin {
        upload_existing: bool,
    },
    CancelJoin,
    SyncNow,
    UploadExisting,
    Pairing,
    Devices,
    Revoke {
        id: String,
    },
    /// 设备丢了：撤销（`id` 有值时）并换密钥
    LostDevice {
        id: Option<String>,
    },
    Stop {
        wipe_server: bool,
    },
    SetAllowInsecure(bool),
    RetryKey,
    RestoreKey {
        code: String,
    },
    Diagnostics,
}

#[derive(Debug)]
pub enum Reply {
    View(SyncView),
    Preview(JoinPreviewView),
    Pairing(PairingView),
    Devices(Vec<DeviceItem>),
    Rotation(RotationView),
    Diagnostics(DiagnosticsView),
}

pub type CallResult = Result<Reply, SyncErrorView>;

enum Msg {
    Call(Request, Sender<CallResult>),
    Nudge,
    Shutdown(Sender<()>),
}

// ---------------------------------------------------------------------------
// 纯函数
// ---------------------------------------------------------------------------

/// 引擎的错误 → 界面的错误码。
pub fn error_code(e: &SyncError) -> &'static str {
    match e {
        SyncError::NotConfigured => "not_configured",
        SyncError::Unauthorized => "unauthorized",
        SyncError::Revoked => "revoked",
        SyncError::SpaceClosed => "space_closed",
        SyncError::InviteRequired => "invite_required",
        SyncError::Quota => "quota",
        SyncError::ProtocolUnsupported(_) => "protocol",
        SyncError::Cancelled => "cancelled",
        SyncError::Api(ApiError::Network(_)) => "network",
        SyncError::Api(ApiError::Status { status: 429, .. }) => "rate_limited",
        SyncError::Api(ApiError::Status { status, .. }) if *status >= 500 => "server_error",
        SyncError::Api(ApiError::Status { .. }) => "server_refused",
        SyncError::Api(ApiError::Decode(_)) => "bad_response",
        SyncError::Db(_) => "db",
        SyncError::Docs(_) => "docs",
        SyncError::BadServer(_) => "bad_server",
        SyncError::ClockAhead => "clock_ahead",
        SyncError::ServerFull => "server_full",
        SyncError::ServerRewound => "server_rewound",
    }
}

fn error_view(e: &SyncError) -> SyncErrorView {
    SyncErrorView {
        code: error_code(e).into(),
        transient: e.is_transient(),
        detail: Some(e.to_string()),
    }
}

/// 别的设备删了一条历史：删本机的录音。两道检查（引擎已经只给纯文件名）：
/// 名字不带路径，并且规范化以后的路径就在规范化以后的录音目录里（防符号链接指到别处）。
/// 返回是否删了文件；文件本来就不在返回 `Ok(false)`。
pub fn delete_recording(dir: &Path, name: &str) -> Result<bool, String> {
    let plain = !name.is_empty()
        && name != "."
        && name != ".."
        && !name.contains(['/', '\\', '\0', ':'])
        && Path::new(name).file_name().and_then(|n| n.to_str()) == Some(name);
    if !plain {
        return Err("not a plain file name".into());
    }
    let path = dir.join(name);
    if std::fs::symlink_metadata(&path).is_err() {
        return Ok(false);
    }
    let root = dir.canonicalize().map_err(|e| e.to_string())?;
    let real = path.canonicalize().map_err(|e| e.to_string())?;
    if real.parent() != Some(root.as_path()) {
        return Err("outside the recordings folder".into());
    }
    if !real.is_file() {
        return Err("not a file".into());
    }
    std::fs::remove_file(&real).map_err(|e| e.to_string())?;
    Ok(true)
}

/// 配对二维码（SVG）。本机生成，不联网。
pub fn qr_svg(text: &str) -> String {
    use qrcode::render::svg;
    use qrcode::{EcLevel, QrCode};
    match QrCode::with_error_correction_level(text.as_bytes(), EcLevel::M) {
        Ok(code) => code
            .render::<svg::Color>()
            .min_dimensions(200, 200)
            .quiet_zone(true)
            .build(),
        Err(_) => String::new(),
    }
}

fn pairing_view(p: &Pairing) -> PairingView {
    let link = p.to_link();
    PairingView {
        qr_svg: qr_svg(&link),
        code: p.key.to_code(),
        server: p.server.clone(),
        link,
    }
}

fn clamp(v: u64) -> u32 {
    v.min(u64::from(u32::MAX)) as u32
}

fn report_view(r: &SyncReport, at_ms: i64) -> ReportView {
    ReportView {
        at_ms,
        pulled: clamp(r.pulled),
        applied: clamp(r.applied),
        pushed: clamp(r.pushed),
        deferred: clamp(r.deferred),
        rejected: clamp(r.rejected),
        failed: clamp(r.failed),
        quarantined: clamp(r.quarantined),
        too_large: clamp(r.too_large),
        removed_files: r.removed_files.len() as u32,
        bytes_up: clamp(r.bytes_up),
        bytes_down: clamp(r.bytes_down),
    }
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// 本机名字（设备列表里显示）：主机名去掉 `.local`。
pub fn default_device_name() -> String {
    let host = gethostname::gethostname().to_string_lossy().to_string();
    let host = host.trim_end_matches(".local").trim();
    if host.is_empty() {
        std::env::consts::OS.to_string()
    } else {
        host.chars().take(60).collect()
    }
}

// ---------------------------------------------------------------------------
// 对外的句柄
// ---------------------------------------------------------------------------

pub struct SyncHandle {
    tx: Mutex<Sender<Msg>>,
    view: Arc<Mutex<SyncView>>,
    /// 引擎的取消标志（引擎打开后才有）
    cancel: Arc<Mutex<Option<Arc<AtomicBool>>>>,
    thread: Mutex<Option<std::thread::JoinHandle<()>>>,
}

impl SyncHandle {
    pub fn start(cfg: Config, host: Arc<dyn Host>, secrets: Arc<dyn SecretStore>) -> Arc<Self> {
        let (tx, rx) = mpsc::channel();
        let view = Arc::new(Mutex::new(SyncView {
            state: "off".into(),
            ..Default::default()
        }));
        let cancel = Arc::new(Mutex::new(None));
        let mut worker = Worker {
            settings: host.load_settings(),
            cfg,
            host,
            secrets,
            engine: None,
            pending_join: None,
            view: view.clone(),
            cancel: cancel.clone(),
            state: State::Off,
            error: None,
            backoff: Backoff::default(),
            retry_at: None,
            due_at: None,
            last_attempt: None,
            last_wall: SystemTime::now(),
            last_report: None,
            last_sync_ms: None,
            clock_skew_ms: 0,
            old_spaces_open: 0,
            recent_errors: Vec::new(),
        };
        let thread = std::thread::Builder::new()
            .name("spext-sync".into())
            .spawn(move || worker.run(rx))
            .ok();
        Arc::new(Self {
            tx: Mutex::new(tx),
            view,
            cancel,
            thread: Mutex::new(thread),
        })
    }

    fn send(&self, msg: Msg) -> bool {
        self.tx
            .lock()
            .map(|tx| tx.send(msg).is_ok())
            .unwrap_or(false)
    }

    /// 发一个请求等结果（阻塞：正在同步时等这次同步做完；在后台线程里调）。
    pub fn call(&self, req: Request) -> CallResult {
        if matches!(req, Request::Stop { .. }) {
            // 停止同步：先让正在进行的同步在下一页 / 下一批停下
            self.cancel_current();
        }
        let (tx, rx) = mpsc::channel();
        if !self.send(Msg::Call(req, tx)) {
            return Err(SyncErrorView::new("not_running", None));
        }
        rx.recv()
            .unwrap_or_else(|_| Err(SyncErrorView::new("not_running", None)))
    }

    /// 当前状态（不等同步线程）。
    pub fn view(&self) -> SyncView {
        self.view.lock().map(|v| v.clone()).unwrap_or_default()
    }

    /// 本地有改动（模式改了之类不在库里的数据）：稍后同步。
    pub fn nudge(&self) {
        self.send(Msg::Nudge);
    }

    fn cancel_current(&self) {
        if let Ok(c) = self.cancel.lock() {
            if let Some(flag) = c.as_ref() {
                flag.store(true, Ordering::SeqCst);
            }
        }
    }

    /// 退出应用时：停下正在进行的同步，有待推送的再推一次，最多等 `wait`。
    pub fn shutdown(&self, wait: Duration) {
        self.cancel_current();
        let (tx, rx) = mpsc::channel();
        if self.send(Msg::Shutdown(tx)) {
            let _ = rx.recv_timeout(wait);
        }
    }

    /// 测试用：等同步线程结束（先 [`SyncHandle::shutdown`]）。
    pub fn join(&self) {
        if let Some(t) = self.thread.lock().ok().and_then(|mut t| t.take()) {
            let _ = t.join();
        }
    }
}

// ---------------------------------------------------------------------------
// 同步线程
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Off,
    Idle,
    Retrying,
    Stopped,
    KeyUnavailable,
}

struct Worker {
    cfg: Config,
    host: Arc<dyn Host>,
    secrets: Arc<dyn SecretStore>,
    settings: SyncSettings,
    engine: Option<Engine>,
    /// 预览过、等用户确认的加入
    pending_join: Option<Account>,
    view: Arc<Mutex<SyncView>>,
    cancel: Arc<Mutex<Option<Arc<AtomicBool>>>>,
    state: State,
    error: Option<SyncErrorView>,
    backoff: Backoff,
    /// 退避到这个时候再自动重试
    retry_at: Option<Instant>,
    /// 到这个时候同步一次（启动、有改动的信号、手动）
    due_at: Option<Instant>,
    last_attempt: Option<Instant>,
    last_wall: SystemTime,
    last_report: Option<ReportView>,
    last_sync_ms: Option<i64>,
    clock_skew_ms: i64,
    old_spaces_open: u32,
    recent_errors: Vec<(i64, String, String)>,
}

type R<T> = Result<T, SyncErrorView>;

fn db_err(e: SyncError) -> SyncErrorView {
    error_view(&e)
}

impl Worker {
    fn run(&mut self, rx: mpsc::Receiver<Msg>) {
        self.resume();
        loop {
            let wait = self.next_wait();
            match rx.recv_timeout(wait) {
                Ok(Msg::Call(req, reply)) => {
                    let result = self.handle(req);
                    self.publish();
                    let _ = reply.send(result);
                }
                Ok(Msg::Nudge) => {
                    if self.engine.is_some() {
                        self.schedule(self.cfg.debounce);
                    }
                }
                Ok(Msg::Shutdown(done)) => {
                    self.final_push();
                    let _ = done.send(());
                    return;
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            self.auto();
        }
    }

    fn schedule(&mut self, after: Duration) {
        let at = Instant::now() + after;
        self.due_at = Some(self.due_at.map_or(at, |d| d.min(at)));
    }

    fn next_wait(&self) -> Duration {
        let mut wait = self.cfg.tick;
        let now = Instant::now();
        for at in [self.due_at, self.retry_at].into_iter().flatten() {
            wait = wait.min(at.saturating_duration_since(now));
        }
        wait.max(Duration::from_millis(10))
    }

    fn active(&self) -> bool {
        self.engine.is_some() && matches!(self.state, State::Idle | State::Retrying)
    }

    /// 启动时：设置里开着同步就读密钥、打开引擎。
    fn resume(&mut self) {
        if !self.settings.enabled {
            self.publish();
            return;
        }
        self.load_key_and_open();
        if self.engine.is_some() {
            self.schedule(self.cfg.startup_delay);
        }
        self.publish();
    }

    fn load_key_and_open(&mut self) {
        match self.secrets.get(&self.settings.space) {
            Ok(Some(code)) => match SyncKey::from_code(&code) {
                Ok(key) => {
                    if let Err(e) = self.activate(key) {
                        self.fail(e);
                    }
                }
                Err(_) => self.key_unavailable("bad_key".into()),
            },
            Ok(None) => self.key_unavailable("missing".into()),
            Err(SecretError::Unsupported) => self.key_unavailable("unsupported".into()),
            Err(SecretError::Failed(e)) => self.key_unavailable(e),
        }
    }

    fn key_unavailable(&mut self, detail: String) {
        log::warn!("Sync: cannot read the sync key from secure storage ({detail})");
        self.engine = None;
        self.state = State::KeyUnavailable;
        self.error = Some(SyncErrorView::new("key_unavailable", Some(detail)));
    }

    fn open_engine(&mut self) -> R<()> {
        if self.engine.is_some() {
            return Ok(());
        }
        let raw = UreqClient::new(self.cfg.http_timeout)
            .allow_insecure_http(self.settings.allow_insecure_http);
        let mut engine = Engine::open(
            &Paths {
                history: Some(self.cfg.history_db.clone()),
                lexicon: Some(self.cfg.spext_db.clone()),
                state: self.cfg.state_db.clone(),
            },
            Arc::new(raw),
            Arc::new(SystemClock),
            self.host.docs(),
        )
        .map_err(db_err)?;
        engine.options.allow_insecure_http = self.settings.allow_insecure_http;
        let view = self.view.clone();
        let host = self.host.clone();
        engine.on_progress(move |p| {
            let pv = match p {
                Progress::Pulling { cursor, head } => ProgressView {
                    phase: "pull".into(),
                    done: clamp(cursor),
                    total: clamp(head),
                },
                Progress::Pushing { done, remaining } => ProgressView {
                    phase: "push".into(),
                    done: clamp(done),
                    total: clamp(done.saturating_add(remaining)),
                },
            };
            if let Ok(mut v) = view.lock() {
                v.progress = Some(pv);
                host.status(&v);
            }
        });
        if let Ok(mut c) = self.cancel.lock() {
            *c = Some(engine.cancel_flag());
        }
        self.engine = Some(engine);
        Ok(())
    }

    fn close_engine(&mut self) {
        self.engine = None;
        if let Ok(mut c) = self.cancel.lock() {
            *c = None;
        }
    }

    fn account(&self, key: SyncKey) -> Account {
        Account {
            server: self.settings.server.clone(),
            key,
            invite: self.settings.invite.clone(),
            device_name: self.settings.device_name.clone(),
            platform: self.cfg.platform.clone(),
        }
    }

    /// 用已有的设置和这把密钥开同步（启动、恢复密钥、换了开关后重开）。
    fn activate(&mut self, key: SyncKey) -> Result<(), SyncError> {
        self.open_engine().map_err(|e| SyncError::Db(e.code))?;
        let account = self.account(key);
        let engine = self.engine.as_mut().ok_or(SyncError::NotConfigured)?;
        engine.set_account(account)?;
        self.state = State::Idle;
        self.error = None;
        self.backoff.on_success();
        self.retry_at = None;
        Ok(())
    }

    // ---- 自动同步

    fn auto(&mut self) {
        // 睡眠唤醒：两次醒来之间墙钟过了很久（线程每 tick 至少醒一次）
        let wall = SystemTime::now();
        let gap = wall
            .duration_since(self.last_wall)
            .unwrap_or(Duration::ZERO);
        self.last_wall = wall;
        let woke = gap > self.cfg.tick * 3 + Duration::from_secs(30);
        if woke && self.engine.is_some() {
            log::info!("Sync: woke up after {gap:?}, syncing");
            if self.state == State::Retrying {
                self.retry_at = None;
            }
            self.due_at = Some(Instant::now());
        }
        if !self.active() {
            return;
        }
        let now = Instant::now();
        if self.retry_at.is_some_and(|t| t > now) {
            return;
        }
        let due = self.due_at.is_some_and(|t| t <= now)
            || self.retry_at.is_some()
            || self
                .last_attempt
                .is_none_or(|t| now.duration_since(t) >= self.cfg.periodic)
            || self.pending_push() > 0;
        if due {
            self.sync_once();
        }
    }

    fn pending_push(&self) -> u64 {
        self.engine
            .as_ref()
            .and_then(|e| e.status().ok())
            .map_or(0, |s| s.pending_push)
    }

    /// 同步一次并处理结果。
    fn sync_once(&mut self) {
        let Some(engine) = self.engine.as_mut() else {
            return;
        };
        self.due_at = None;
        self.retry_at = None;
        self.last_attempt = Some(Instant::now());
        if let Ok(mut v) = self.view.lock() {
            v.state = "syncing".into();
            self.host.status(&v);
        }
        let result = engine.sync();
        match result {
            Ok(report) => self.on_report(report),
            Err(SyncError::Cancelled) => {}
            Err(e) => self.fail(e),
        }
        self.publish();
    }

    fn on_report(&mut self, report: SyncReport) {
        let was_stopped = self.state == State::Stopped || self.error.is_some();
        self.state = State::Idle;
        self.error = None;
        self.backoff.on_success();
        let at = now_ms();
        self.last_sync_ms = Some(at);
        self.clock_skew_ms = report.clock_skew_ms;
        self.old_spaces_open = report.old_spaces_open;
        self.last_report = Some(report_view(&report, at));
        for name in &report.removed_files {
            match delete_recording(&self.cfg.recordings, name) {
                Ok(_) => {}
                Err(e) => log::warn!("Sync: not deleting a recording removed elsewhere: {e}"),
            }
        }
        if !report.changed.is_empty() {
            self.host.applied(&report.changed);
        }
        if was_stopped {
            self.host.alert(None);
        }
    }

    fn fail(&mut self, e: SyncError) {
        let view = error_view(&e);
        log::warn!("Sync failed ({}): {e}", view.code);
        self.recent_errors
            .insert(0, (now_ms(), view.code.clone(), e.to_string()));
        self.recent_errors.truncate(10);
        if e.is_transient() {
            self.state = State::Retrying;
            let jitter = f64::from(now_ms().rem_euclid(1000) as u32) / 1000.0;
            let delay = self
                .backoff
                .on_error(&e, jitter)
                .unwrap_or(self.cfg.periodic);
            self.retry_at = Some(Instant::now() + delay);
        } else {
            // 要用户处理的：停掉自动同步、报一次通知
            let first = self.state != State::Stopped;
            self.state = State::Stopped;
            self.retry_at = None;
            if first {
                self.host.alert(Some(&view.code));
            }
        }
        self.error = Some(view);
    }

    fn final_push(&mut self) {
        // 取消标志是给正在进行的那次同步的；这里重新开始
        if let Ok(c) = self.cancel.lock() {
            if let Some(f) = c.as_ref() {
                f.store(false, Ordering::SeqCst);
            }
        }
        if !self.active() || self.pending_push() == 0 {
            return;
        }
        if let Some(engine) = self.engine.as_mut() {
            if let Err(e) = engine.push_only() {
                log::info!("Sync: final push on exit did not finish: {e}");
            }
        }
    }

    fn publish(&self) {
        let (host, secure) = spext_sync::transport::check_server(
            &self.settings.server,
            self.settings.allow_insecure_http,
        )
        .map(|u| (u.host, u.secure))
        .unwrap_or_default();
        let state = match self.state {
            State::Off => "off",
            State::Idle => "idle",
            State::Retrying => "retrying",
            State::Stopped => "stopped",
            State::KeyUnavailable => "key_unavailable",
        };
        let status = self.engine.as_ref().and_then(|e| e.status().ok());
        let view = SyncView {
            state: state.into(),
            server: self.settings.server.clone(),
            host,
            secure,
            device_name: self.settings.device_name.clone(),
            last_sync_ms: self
                .last_sync_ms
                .or_else(|| status.as_ref().and_then(|s| s.last_sync_ms)),
            pending_push: status.as_ref().map_or(0, |s| clamp(s.pending_push)),
            error: self.error.clone(),
            clock_skew_ms: self.clock_skew_ms,
            old_spaces_open: self.old_spaces_open,
            upload_pending: self.settings.upload_pending,
            allow_insecure_http: self.settings.allow_insecure_http,
            progress: None,
            last_report: self.last_report.clone(),
            device_id: status
                .as_ref()
                .map(|s| s.device.clone())
                .unwrap_or_default(),
        };
        if let Ok(mut v) = self.view.lock() {
            *v = view.clone();
        }
        self.host.status(&view);
    }

    fn save_settings(&mut self) {
        self.host.save_settings(&self.settings);
    }

    // ---- 请求

    fn handle(&mut self, req: Request) -> CallResult {
        match req {
            Request::Status => Ok(Reply::View(self.current_view())),
            Request::Start {
                server,
                invite,
                device_name,
            } => self.start(server, invite, device_name),
            Request::PreviewJoin {
                text,
                server,
                device_name,
            } => self.preview_join(&text, server, device_name),
            Request::ConfirmJoin { upload_existing } => self.confirm_join(upload_existing),
            Request::CancelJoin => {
                self.cancel_join();
                Ok(Reply::View(self.current_view()))
            }
            Request::SyncNow => {
                if self.engine.is_none() {
                    return Err(SyncErrorView::new("not_configured", None));
                }
                if self.state == State::Stopped || self.state == State::Retrying {
                    self.state = State::Idle;
                }
                self.sync_once();
                Ok(Reply::View(self.current_view()))
            }
            Request::UploadExisting => {
                let engine = self.engine_mut()?;
                engine.upload_existing().map_err(db_err)?;
                self.settings.upload_pending = false;
                self.save_settings();
                self.schedule(Duration::ZERO);
                Ok(Reply::View(self.current_view()))
            }
            Request::Pairing => {
                let engine = self.engine_mut()?;
                let pairing = engine
                    .account()
                    .map(|a| a.pairing())
                    .ok_or_else(|| SyncErrorView::new("not_configured", None))?;
                Ok(Reply::Pairing(pairing_view(&pairing)))
            }
            Request::Devices => {
                let engine = self.engine_mut()?;
                let list = engine.devices().map_err(db_err)?;
                Ok(Reply::Devices(list.into_iter().map(device_item).collect()))
            }
            Request::Revoke { id } => {
                let engine = self.engine_mut()?;
                engine.revoke(&id).map_err(db_err)?;
                Ok(Reply::View(self.current_view()))
            }
            Request::LostDevice { id } => self.lost_device(id),
            Request::Stop { wipe_server } => self.stop(wipe_server),
            Request::SetAllowInsecure(allow) => self.set_allow_insecure(allow),
            Request::RetryKey => {
                if !self.settings.enabled {
                    return Err(SyncErrorView::new("not_configured", None));
                }
                self.load_key_and_open();
                if self.engine.is_some() {
                    self.schedule(Duration::ZERO);
                }
                Ok(Reply::View(self.current_view()))
            }
            Request::RestoreKey { code } => self.restore_key(&code),
            Request::Diagnostics => Ok(Reply::Diagnostics(self.diagnostics())),
        }
    }

    fn current_view(&self) -> SyncView {
        self.publish();
        self.view.lock().map(|v| v.clone()).unwrap_or_default()
    }

    fn engine_mut(&mut self) -> R<&mut Engine> {
        self.engine
            .as_mut()
            .ok_or_else(|| SyncErrorView::new("not_configured", None))
    }

    /// 打开过引擎但没开成同步（预览后取消、开始失败）：退出、删掉触发器，库里不留同步的记账。
    fn rollback(&mut self) {
        if self.settings.enabled {
            return;
        }
        if let Some(engine) = self.engine.as_mut() {
            if let Err(e) = engine.leave(false) {
                log::warn!("Sync: cleaning up after a cancelled setup failed: {e}");
            }
        }
        self.close_engine();
        self.state = State::Off;
    }

    fn start(&mut self, server: String, invite: Option<String>, device_name: String) -> CallResult {
        if self.settings.enabled {
            return Err(SyncErrorView::new("already_enabled", None));
        }
        let server = server.trim().trim_end_matches('/').to_string();
        spext_sync::transport::check_server(&server, self.settings.allow_insecure_http)
            .map_err(|e| SyncErrorView::new("bad_server", Some(e)))?;
        let key = SyncKey::generate();
        let space = key.derive().space_hex();
        self.settings.server = server;
        self.settings.invite = invite
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        self.settings.device_name =
            device_name_or_default(&device_name, &self.settings.device_name);
        self.open_engine()?;
        let account = self.account(key.clone());
        let engine = self.engine_mut()?;
        if let Err(e) = engine.set_account(account) {
            self.rollback();
            return Err(error_view(&e));
        }
        if let Err(e) = self.secrets.set(&space, &key.to_code()) {
            self.rollback();
            return Err(SyncErrorView::new("key_store_failed", Some(e.to_string())));
        }
        // 先连一次服务器（注册本机、新建同步空间、检查邀请码和协议版本），不行就退回去，界面上改了再试
        let checked = self.engine_mut()?.server_status();
        if let Err(e) = checked {
            self.rollback();
            let _ = self.secrets.delete(&space);
            return Err(error_view(&e));
        }
        self.settings.enabled = true;
        self.settings.space = space;
        self.settings.upload_pending = false;
        self.save_settings();
        self.state = State::Idle;
        self.error = None;
        self.schedule(Duration::ZERO);
        Ok(Reply::View(self.current_view()))
    }

    fn preview_join(
        &mut self,
        text: &str,
        server: Option<String>,
        device_name: String,
    ) -> CallResult {
        if self.settings.enabled {
            return Err(SyncErrorView::new("already_enabled", None));
        }
        let server = server
            .map(|s| s.trim().trim_end_matches('/').to_string())
            .filter(|s| !s.is_empty());
        let pairing =
            Pairing::parse_with(text, server.as_deref(), self.settings.allow_insecure_http)
                .map_err(|e| {
                    let code = match e {
                        spext_sync::key::KeyError::Server(_) => "bad_server",
                        spext_sync::key::KeyError::Link => "bad_link",
                        _ => "bad_code",
                    };
                    SyncErrorView::new(code, Some(format!("{e:?}")))
                })?;
        self.open_engine()?;
        let account = Account {
            server: pairing.server,
            key: pairing.key,
            invite: None,
            device_name: device_name_or_default(&device_name, &self.settings.device_name),
            platform: self.cfg.platform.clone(),
        };
        let preview = match self.engine_mut()?.preview_join(&account) {
            Ok(p) => p,
            Err(e) => {
                self.rollback();
                return Err(error_view(&e));
            }
        };
        self.pending_join = Some(account);
        Ok(Reply::Preview(JoinPreviewView {
            server: preview.server,
            host: preview.host,
            secure: preview.secure,
            same_space: preview.same_space,
            local_records: clamp(preview.local_records),
        }))
    }

    fn confirm_join(&mut self, upload_existing: bool) -> CallResult {
        let account = self
            .pending_join
            .take()
            .ok_or_else(|| SyncErrorView::new("no_pending_join", None))?;
        let space = account.key.derive().space_hex();
        if let Err(e) = self.secrets.set(&space, &account.key.to_code()) {
            self.rollback();
            return Err(SyncErrorView::new("key_store_failed", Some(e.to_string())));
        }
        self.open_engine()?;
        let joined = self
            .engine_mut()?
            .join(account.clone(), JoinOptions { upload_existing });
        let checked = joined.and_then(|_| match self.engine.as_mut() {
            Some(e) => e.server_status().map(|_| ()),
            None => Err(SyncError::NotConfigured),
        });
        if let Err(e) = checked {
            self.rollback();
            let _ = self.secrets.delete(&space);
            return Err(error_view(&e));
        }
        self.settings.enabled = true;
        self.settings.server = account.server;
        self.settings.invite = None;
        self.settings.device_name = account.device_name;
        self.settings.space = space;
        self.settings.upload_pending = !upload_existing;
        self.save_settings();
        self.state = State::Idle;
        self.error = None;
        self.schedule(Duration::ZERO);
        Ok(Reply::View(self.current_view()))
    }

    fn cancel_join(&mut self) {
        self.pending_join = None;
        self.rollback();
    }

    fn lost_device(&mut self, id: Option<String>) -> CallResult {
        let old_space = self.settings.space.clone();
        let engine = self.engine_mut()?;
        if let Some(id) = id {
            match engine.revoke(&id) {
                Ok(()) => {}
                // 网络之类：什么都没变，让用户再试
                Err(e) if e.is_transient() => return Err(error_view(&e)),
                // 撤销不了（比如本机自己被撤销了）也照样换密钥：换密钥才真正挡住拿着旧密钥的人
                Err(e) => log::warn!("Sync: revoking the lost device failed, rotating anyway: {e}"),
            }
        }
        let rotation = engine.rotate().map_err(db_err)?;
        // 新密钥已经生效：马上存（哪怕新空间还没推完）
        let new_space = rotation.pairing.key.derive().space_hex();
        if let Err(e) = self
            .secrets
            .set(&new_space, &rotation.pairing.key.to_code())
        {
            // 存不进去：密钥只在内存里，界面上显示出来，提醒用户记下或在别的设备上重新加入
            log::warn!("Sync: could not store the new sync key: {e}");
            self.error = Some(SyncErrorView::new("key_store_failed", Some(e.to_string())));
        } else if new_space != old_space {
            let _ = self.secrets.delete(&old_space);
        }
        self.settings.space = new_space;
        self.save_settings();
        if let Some(r) = rotation.report.as_ref() {
            self.old_spaces_open = r.old_spaces_open;
            self.last_report = Some(report_view(r, now_ms()));
        } else if !rotation.old_space_closed {
            self.old_spaces_open = self.old_spaces_open.max(1);
        }
        if rotation.error.is_some() {
            self.schedule(self.cfg.tick);
        }
        Ok(Reply::Rotation(RotationView {
            pairing: pairing_view(&rotation.pairing),
            old_space_closed: rotation.old_space_closed,
            error: rotation.error.as_ref().map(error_view),
        }))
    }

    fn stop(&mut self, wipe_server: bool) -> CallResult {
        if !self.settings.enabled && self.engine.is_none() {
            return Ok(Reply::View(self.current_view()));
        }
        match self.engine.as_mut() {
            Some(engine) => engine.leave(wipe_server).map_err(db_err)?,
            None => {
                // 读不到密钥时停止：清不了服务端，只删本机的触发器
                if wipe_server {
                    return Err(SyncErrorView::new("key_unavailable", None));
                }
                for path in [&self.cfg.history_db, &self.cfg.spext_db] {
                    if let Ok(conn) = Connection::open(path) {
                        if let Err(e) = spext_sync::hooks::uninstall(&conn) {
                            log::warn!("Sync: removing the sync triggers failed: {e}");
                        }
                    }
                }
            }
        }
        if !self.settings.space.is_empty() {
            if let Err(e) = self.secrets.delete(&self.settings.space) {
                log::warn!("Sync: could not delete the sync key: {e}");
            }
        }
        self.close_engine();
        self.settings.enabled = false;
        self.settings.space.clear();
        self.settings.upload_pending = false;
        self.settings.invite = None;
        self.save_settings();
        self.state = State::Off;
        self.error = None;
        self.last_report = None;
        self.last_sync_ms = None;
        self.old_spaces_open = 0;
        self.clock_skew_ms = 0;
        self.host.alert(None);
        Ok(Reply::View(self.current_view()))
    }

    fn set_allow_insecure(&mut self, allow: bool) -> CallResult {
        self.settings.allow_insecure_http = allow;
        self.save_settings();
        // HTTP 客户端是打开引擎时建的：重开一次，同一个账户（同一个空间不会重新登记数据）
        if let Some(account) = self.engine.as_ref().and_then(|e| e.account().cloned()) {
            self.close_engine();
            if let Err(e) = self.activate(account.key) {
                self.fail(e);
            } else {
                self.schedule(Duration::ZERO);
            }
        }
        Ok(Reply::View(self.current_view()))
    }

    fn restore_key(&mut self, code: &str) -> CallResult {
        if !self.settings.enabled {
            return Err(SyncErrorView::new("not_configured", None));
        }
        // 同步码或配对链接都行
        let key = SyncKey::from_code(code.trim())
            .or_else(|_| {
                Pairing::parse_with(code, None, true)
                    .map(|p| p.key)
                    .map_err(|_| ())
            })
            .map_err(|_| SyncErrorView::new("bad_code", None))?;
        if key.derive().space_hex() != self.settings.space {
            return Err(SyncErrorView::new("wrong_space", None));
        }
        self.secrets
            .set(&self.settings.space, &key.to_code())
            .map_err(|e| SyncErrorView::new("key_store_failed", Some(e.to_string())))?;
        if let Err(e) = self.activate(key) {
            self.fail(e);
        } else {
            self.schedule(Duration::ZERO);
        }
        Ok(Reply::View(self.current_view()))
    }

    fn diagnostics(&self) -> DiagnosticsView {
        let mut collections = Vec::new();
        for path in [&self.cfg.history_db, &self.cfg.spext_db] {
            if let Ok(stats) = collection_stats(path) {
                collections.extend(stats);
            }
        }
        DiagnosticsView {
            collections,
            pending: pending_stats(&self.cfg.state_db).unwrap_or_default(),
            recent_errors: self.recent_errors.clone(),
        }
    }
}

/// 界面上填的名字；没填用上次的，再没有用主机名。
fn device_name_or_default(name: &str, previous: &str) -> String {
    let name = Some(name.trim())
        .filter(|n| !n.is_empty())
        .unwrap_or(previous.trim());
    if name.is_empty() {
        default_device_name()
    } else {
        name.chars().take(60).collect()
    }
}

fn device_item(d: DeviceView) -> DeviceItem {
    DeviceItem {
        id: d.id,
        verified: d.verified,
        name: d.name,
        platform: d.platform,
        last_seen_ms: d.last_seen,
        revoked: d.revoked,
        this_device: d.this_device,
    }
}

fn open_ro(path: &Path) -> rusqlite::Result<Connection> {
    Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
}

fn has_table(conn: &Connection, name: &str) -> rusqlite::Result<bool> {
    Ok(conn
        .query_row(
            "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1",
            [name],
            |_| Ok(()),
        )
        .optional()?
        .is_some())
}

/// 一个库里各集合的同步记账（诊断用）。
pub fn collection_stats(path: &Path) -> rusqlite::Result<Vec<CollectionStat>> {
    if !path.exists() {
        return Ok(vec![]);
    }
    let conn = open_ro(path)?;
    if !has_table(&conn, "spext_sync_rows")? {
        return Ok(vec![]);
    }
    let mut out: Vec<CollectionStat> = conn
        .prepare(
            "SELECT coll, COUNT(*), SUM(deleted), SUM(gone) FROM spext_sync_rows GROUP BY coll ORDER BY coll",
        )?
        .query_map([], |r| {
            Ok(CollectionStat {
                coll: r.get(0)?,
                synced: r.get::<_, i64>(1)?.max(0) as u32,
                deleted: r.get::<_, i64>(2)?.max(0) as u32,
                forgotten: r.get::<_, i64>(3)?.max(0) as u32,
                pending_push: 0,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    let dirty: Vec<(String, i64)> = conn
        .prepare("SELECT coll, COUNT(*) FROM spext_sync_dirty GROUP BY coll")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    for (coll, n) in dirty {
        match out.iter_mut().find(|c| c.coll == coll) {
            Some(c) => c.pending_push = n.max(0) as u32,
            None => out.push(CollectionStat {
                coll,
                pending_push: n.max(0) as u32,
                ..Default::default()
            }),
        }
    }
    Ok(out)
}

fn pending_stats(path: &Path) -> rusqlite::Result<Vec<(String, u32)>> {
    if !path.exists() {
        return Ok(vec![]);
    }
    let conn = open_ro(path)?;
    if !has_table(&conn, "pending")? {
        return Ok(vec![]);
    }
    let rows = conn
        .prepare("SELECT kind, COUNT(*) FROM pending GROUP BY kind ORDER BY kind")?
        .query_map([], |r| Ok((r.get(0)?, r.get::<_, i64>(1)?.max(0) as u32)))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recordings_are_only_deleted_inside_the_recordings_folder() {
        let dir = tempfile::tempdir().unwrap();
        let rec = dir.path().join("recordings");
        std::fs::create_dir(&rec).unwrap();
        std::fs::write(rec.join("handy-1.wav"), b"x").unwrap();
        std::fs::write(dir.path().join("secret.txt"), b"keep").unwrap();
        assert_eq!(delete_recording(&rec, "handy-1.wav"), Ok(true));
        assert!(!rec.join("handy-1.wav").exists());
        assert_eq!(delete_recording(&rec, "handy-1.wav"), Ok(false));
        for bad in ["../secret.txt", "..", ".", "", "a/b.wav", "a\\b.wav", "c:x"] {
            assert!(delete_recording(&rec, bad).is_err(), "{bad}");
        }
        assert!(dir.path().join("secret.txt").exists());
        // 录音目录里的符号链接指到外面：不删外面的文件
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(dir.path().join("secret.txt"), rec.join("link.wav"))
                .unwrap();
            assert!(delete_recording(&rec, "link.wav").is_err());
            assert!(dir.path().join("secret.txt").exists());
        }
    }

    #[test]
    fn error_codes_cover_permanent_and_transient_errors() {
        assert_eq!(error_code(&SyncError::ClockAhead), "clock_ahead");
        assert_eq!(error_code(&SyncError::ServerRewound), "server_rewound");
        assert_eq!(
            error_code(&SyncError::Api(ApiError::Network("x".into()))),
            "network"
        );
        let v = error_view(&SyncError::Api(ApiError::Network("x".into())));
        assert!(v.transient);
        assert!(!error_view(&SyncError::Revoked).transient);
        assert_eq!(
            error_code(&SyncError::Api(ApiError::Decode("x".into()))),
            "bad_response"
        );
    }

    #[test]
    fn the_pairing_qr_code_is_an_svg_made_locally() {
        let svg = qr_svg("spext://sync/join?v=1&s=https%3A%2F%2Fexample.com&k=SPEXT1-ABC");
        assert!(svg.starts_with("<?xml") || svg.starts_with("<svg"));
        assert!(svg.contains("<svg"));
        assert!(!svg.contains("http://") || svg.contains("www.w3.org"));
    }
}
