//! 本机内置 LLM（M1 工作包 7）：LLM 服务商里的「本机内置」。
//!
//! 推理是随应用分发的 llama-server（`resources/spext-llm/`），按需启动；进程管理、守护、
//! 模型目录和按硬件推荐在 `crates/spext-llm`。这里接 Handy：
//!
//! - 服务商：`spext_local`，设置里存的地址是占位的；每次请求前 [`resolve`] 确保服务在跑，
//!   换成真实地址和本次的 API 密钥，再走 Handy 原来的 `llm_client`。SPEXT 的校正和 Handy 自己的
//!   后处理流程都经过这里。
//! - 生命周期：和识别模型一样，空闲时间跟随 Handy 的「模型卸载」设置，录音时不算空闲；
//!   开始录音时 [`prewarm`]；应用退出由守护保证 llama-server 跟着退出（见 `spext_llm::guard`）。
//!   GPU 上加载失败（进程退出、超时）自动换纯 CPU 再试一次，之后这次运行都用 CPU。
//! - 模型：用 Handy 的断点续传下载器（大小、sha256 校验），地址按工作包 2 的镜像设置，
//!   放在应用数据目录的 `models/spext-llm/`。下载完成时当前服务商没配置好就切到「本机内置」，
//!   用户已经配好的不动。

use crate::managers::model::download::{HttpDownloadEvent, HttpDownloadOutcome};
use crate::managers::model::ModelManager;
use crate::settings::{
    get_settings, write_settings, AppSettings, ModelUnloadTimeout, PostProcessApiFormat,
    PostProcessProvider, TranscribeAcceleratorSetting,
};
use hf_hub::api::tokio::CancellationToken;
use log::{debug, info, warn};
use serde::Serialize;
use specta::Type;
use spext_llm::catalog::{self, LlmModel};
use spext_llm::server::{LlamaServer, ServerOptions, StartError};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

/// 服务商 id。
pub const PROVIDER_ID: &str = "spext_local";
/// 设置里存的占位地址（真实地址每次启动才知道）。
const PLACEHOLDER_URL: &str = "spext-local://builtin";
/// 资源目录里的 llama-server。
#[cfg(windows)]
const SERVER_RESOURCE: &str = "resources/spext-llm/llama-server.exe";
#[cfg(not(windows))]
const SERVER_RESOURCE: &str = "resources/spext-llm/llama-server";
/// 开发和评测时指定 llama-server 的位置。
const SERVER_ENV: &str = "SPEXT_LLAMA_SERVER";
/// 空闲检查的间隔（和 Handy 识别模型的空闲检查一样）。
/// 卸载设成「立即」时，最后一次用完多久后关（盖住录音结束到识别完的空档）。
const IMMEDIATE_GRACE: Duration = Duration::from_secs(10);
const IDLE_CHECK: Duration = Duration::from_secs(10);

// ---------------------------------------------------------------------------
// 守护进程入口
// ---------------------------------------------------------------------------

/// 这个可执行文件能当守护（`main` 里处理了 `--spext-llm-guard`）。测试程序不能，直接启动 llama-server。
static GUARD_CAPABLE: AtomicBool = AtomicBool::new(false);

/// `main` 最前面调用：是守护就跑守护并返回退出码；否则记下「本程序能当守护」。
pub fn handle_guard_invocation() -> Option<i32> {
    if spext_llm::is_guard_invocation() {
        return Some(spext_llm::run_guard());
    }
    GUARD_CAPABLE.store(true, Ordering::SeqCst);
    None
}

// ---------------------------------------------------------------------------
// 服务商
// ---------------------------------------------------------------------------

fn provider_entry() -> PostProcessProvider {
    PostProcessProvider {
        id: PROVIDER_ID.to_string(),
        // 界面上显示的名字由前端按语言换（src/spext/local-llm/）
        label: "Built-in (on this device)".to_string(),
        base_url: PLACEHOLDER_URL.to_string(),
        allow_base_url_edit: false,
        models_endpoint: None,
        supports_structured_output: false,
        api_format: PostProcessApiFormat::OpenAi,
    }
}

/// 服务商列表里没有「本机内置」就加上（放在「自定义」前面）。Handy 的 `get_settings` 里调用，改了返回 `true`。
pub fn ensure_provider(settings: &mut AppSettings) -> bool {
    if let Some(p) = settings
        .post_process_providers
        .iter_mut()
        .find(|p| p.id == PROVIDER_ID)
    {
        // 地址等字段由这里决定，旧版本存的不对就改回来
        let want = provider_entry();
        if p.base_url != want.base_url || p.allow_base_url_edit || p.models_endpoint.is_some() {
            *p = PostProcessProvider {
                label: p.label.clone(),
                ..want
            };
            return true;
        }
        return false;
    }
    let at = settings
        .post_process_providers
        .iter()
        .position(|p| p.id == "custom")
        .unwrap_or(settings.post_process_providers.len());
    settings.post_process_providers.insert(at, provider_entry());
    true
}

pub fn is_local(provider_id: &str) -> bool {
    provider_id == PROVIDER_ID
}

/// 设置里给「本机内置」选的模型。
fn selected_model(settings: &AppSettings) -> Option<&'static LlmModel> {
    settings
        .post_process_models
        .get(PROVIDER_ID)
        .and_then(|id| catalog::find(id.trim()))
}

/// 「本机内置」能不能用：这个构建带了 llama-server、选了模型、模型已下载。
pub fn ready(settings: &AppSettings) -> bool {
    let Some(shared) = SHARED.get() else {
        return false;
    };
    shared.server_exe().is_some()
        && selected_model(settings).is_some_and(|m| shared.installed(m).is_some())
}

// ---------------------------------------------------------------------------
// 进程
// ---------------------------------------------------------------------------

struct Slot {
    server: Option<LlamaServer>,
    model_id: Option<&'static str>,
    /// GPU 上加载失败过，这次运行都用 CPU。
    cpu_only: bool,
    /// 连续启动失败次数和下次可以再试的时间（避免每句话都去拉一个起不来的进程）。
    failures: u32,
    retry_after: Option<Instant>,
}

struct Shared {
    /// 随应用分发的 llama-server（启动时找一次）。
    server_exe: Option<PathBuf>,
    /// 要不要用 GPU（应用里看设置；评测里固定）。
    gpu_pref: Box<dyn Fn() -> bool + Send + Sync>,
    models_dir: PathBuf,
    log_path: Option<PathBuf>,
    slot: Mutex<Slot>,
    /// 最近一次用到的时间（毫秒）。
    last_used: AtomicU64,
    /// 正在用（请求还没返回）的次数，大于 0 时不卸载。
    in_use: AtomicUsize,
    downloads: Mutex<HashMap<String, CancellationToken>>,
}

static SHARED: OnceLock<Arc<Shared>> = OnceLock::new();

/// 冒烟测试用小模型冒充目录里的模型（大小对不上）。只在测试里打开。
static ANY_SIZE_FOR_TESTS: AtomicBool = AtomicBool::new(false);

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or_default()
}

impl Shared {
    fn touch(&self) {
        self.last_used.store(now_ms(), Ordering::Relaxed);
    }

    fn server_exe(&self) -> Option<PathBuf> {
        self.server_exe.clone().filter(|p| p.is_file())
    }

    fn model_path(&self, model: &LlmModel) -> PathBuf {
        self.models_dir.join(model.filename)
    }

    /// 已下载完（大小对得上；sha256 在下载时校验过）的模型文件。
    fn installed(&self, model: &LlmModel) -> Option<PathBuf> {
        let p = self.model_path(model);
        std::fs::metadata(&p)
            .ok()
            .filter(|m| m.len() == model.size_bytes || ANY_SIZE_FOR_TESTS.load(Ordering::SeqCst))
            .map(|_| p)
    }

    fn gpu_wanted(&self) -> bool {
        (self.gpu_pref)()
    }

    /// 确保选中的模型在跑，返回（地址、密钥）。会阻塞到模型加载完。
    fn ensure(&self, model: &'static LlmModel) -> Result<(String, String), String> {
        let exe = self
            .server_exe()
            .ok_or_else(|| "this build has no llama-server".to_string())?;
        let model_path = self
            .installed(model)
            .ok_or_else(|| format!("model {} is not downloaded", model.id))?;
        let mut slot = self.slot.lock().unwrap_or_else(|e| e.into_inner());
        let same_model = slot.model_id == Some(model.id);
        if let Some(server) = slot.server.as_mut() {
            if same_model && server.is_running() {
                return Ok((server.base_url(), server.api_key().to_string()));
            }
            if !server.is_running() {
                warn!("Built-in LLM server exited unexpectedly; restarting it");
            }
        }
        if let Some(old) = slot.server.take() {
            old.stop();
        }
        if let Some(t) = slot.retry_after {
            if Instant::now() < t {
                return Err("the built-in LLM failed to start recently".into());
            }
        }

        let mut opts = ServerOptions::new(exe, model_path);
        opts.alias = model.id.to_string();
        opts.gpu = self.gpu_wanted() && !slot.cpu_only;
        opts.log_path = self.log_path.clone();
        opts.guard_exe = GUARD_CAPABLE
            .load(Ordering::SeqCst)
            .then(std::env::current_exe)
            .and_then(Result::ok);
        // Handy 给自己的 Metal 关了 residency set（见 lib.rs），llama-server 不需要
        opts.env_remove = vec!["GGML_METAL_NO_RESIDENCY".into()];

        let started = Instant::now();
        let result = match LlamaServer::start(&opts) {
            Err(e @ (StartError::Exited(_) | StartError::Timeout)) if opts.gpu => {
                warn!("Built-in LLM failed to load on the GPU ({e}); retrying on the CPU");
                slot.cpu_only = true;
                opts.gpu = false;
                LlamaServer::start(&opts)
            }
            r => r,
        };
        match result {
            Ok(server) => {
                info!(
                    "Built-in LLM {} ready in {:?} (gpu: {})",
                    model.id,
                    started.elapsed(),
                    server.gpu()
                );
                let out = (server.base_url(), server.api_key().to_string());
                slot.server = Some(server);
                slot.model_id = Some(model.id);
                slot.failures = 0;
                slot.retry_after = None;
                Ok(out)
            }
            Err(e) => {
                slot.failures += 1;
                let wait = Duration::from_secs(5 * 2u64.pow(slot.failures.min(6)));
                slot.retry_after = Some(Instant::now() + wait);
                warn!("Built-in LLM failed to start: {e} (next try in {wait:?})");
                Err(e.to_string())
            }
        }
    }

    fn stop(&self, why: &str) {
        let mut slot = self.slot.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(server) = slot.server.take() {
            info!("Stopping the built-in LLM ({why})");
            server.stop();
        }
        slot.model_id = None;
    }

    fn running(&self) -> bool {
        let mut slot = self.slot.lock().unwrap_or_else(|e| e.into_inner());
        slot.server.as_mut().is_some_and(|s| s.is_running())
    }

    /// 和 Handy 识别模型的空闲卸载一致：跟随「模型卸载」设置，录音时、请求中不算空闲。
    fn idle_tick(&self, app: &AppHandle) {
        // 不阻塞：正在启动时跳过这一轮
        let Ok(mut slot) = self.slot.try_lock() else {
            return;
        };
        let Some(server) = slot.server.as_mut() else {
            return;
        };
        if !server.is_running() {
            warn!("Built-in LLM server exited unexpectedly");
            slot.server = None;
            slot.model_id = None;
            return;
        }
        drop(slot);
        let recording = app
            .try_state::<Arc<crate::managers::audio::AudioRecordingManager>>()
            .is_some_and(|a| a.is_recording());
        if recording || self.in_use.load(Ordering::SeqCst) > 0 {
            self.touch();
            return;
        }
        let limit = match get_settings(app).model_unload_timeout {
            ModelUnloadTimeout::Never => return,
            // 「立即」：校正完就关。留一点余量，别在录音结束、识别还没完的空档里把预热好的模型关掉
            ModelUnloadTimeout::Immediately => IMMEDIATE_GRACE.as_secs(),
            other => other.to_seconds().unwrap_or(u64::MAX / 1000),
        };
        let idle_ms = now_ms().saturating_sub(self.last_used.load(Ordering::Relaxed));
        if idle_ms > limit * 1000 {
            self.stop(&format!("idle for {}s", idle_ms / 1000));
        }
    }
}

/// 应用启动时调用（`initialize_core_logic`）。
pub fn init(app: &AppHandle) {
    let models_dir = crate::portable::app_data_dir(app)
        .map(|d| d.join("models").join("spext-llm"))
        .unwrap_or_else(|_| std::env::temp_dir().join("spext-llm"));
    let log_path = crate::portable::app_log_dir(app)
        .ok()
        .map(|d| d.join("spext-llm-server.log"));
    let server_exe = match std::env::var_os(SERVER_ENV) {
        Some(p) => Some(PathBuf::from(p)),
        None => app
            .path()
            .resolve(SERVER_RESOURCE, tauri::path::BaseDirectory::Resource)
            .ok(),
    };
    info!(
        "Built-in LLM server: {}",
        server_exe
            .as_ref()
            .filter(|p| p.is_file())
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "not bundled".into())
    );
    let settings_app = app.clone();
    let shared = Arc::new(Shared {
        server_exe,
        // Intel Mac 的 llama-server 是纯 CPU 构建；用户在识别设置里强制只用 CPU 时也不用 GPU
        gpu_pref: Box::new(move || {
            !cfg!(all(target_os = "macos", target_arch = "x86_64"))
                && get_settings(&settings_app).transcribe_accelerator
                    != TranscribeAcceleratorSetting::Cpu
        }),
        models_dir,
        log_path,
        slot: Mutex::new(Slot {
            server: None,
            model_id: None,
            cpu_only: false,
            failures: 0,
            retry_after: None,
        }),
        last_used: AtomicU64::new(now_ms()),
        in_use: AtomicUsize::new(0),
        downloads: Mutex::new(HashMap::new()),
    });
    if SHARED.set(shared.clone()).is_err() {
        return;
    }
    let app = app.clone();
    std::thread::Builder::new()
        .name("spext-llm-idle".into())
        .spawn(move || loop {
            std::thread::sleep(IDLE_CHECK);
            shared.idle_tick(&app);
        })
        .ok();
}

/// 评测和测试用：不经过 Tauri 装好进程管理（应用里是 [`init`]）。不用守护，直接启动 llama-server。
#[cfg(test)]
pub(crate) fn install_for_eval(server_exe: PathBuf, models_dir: PathBuf, gpu: bool) {
    let _ = SHARED.set(Arc::new(Shared {
        server_exe: Some(server_exe),
        gpu_pref: Box::new(move || gpu),
        models_dir,
        log_path: Some(std::env::temp_dir().join("spext-llm-eval-server.log")),
        slot: Mutex::new(Slot {
            server: None,
            model_id: None,
            cpu_only: false,
            failures: 0,
            retry_after: None,
        }),
        last_used: AtomicU64::new(now_ms()),
        in_use: AtomicUsize::new(0),
        downloads: Mutex::new(HashMap::new()),
    }));
}

/// 冒烟测试用：不检查模型文件大小。
#[cfg(test)]
pub(crate) fn accept_any_model_size_for_tests() {
    ANY_SIZE_FOR_TESTS.store(true, Ordering::SeqCst);
}

/// 评测用：在跑的 llama-server 的进程号。
#[cfg(test)]
pub(crate) fn server_pid_for_eval() -> Option<u32> {
    let shared = SHARED.get()?;
    let slot = shared.slot.lock().ok()?;
    slot.server.as_ref().map(|s| s.server_pid())
}

/// 评测用：停掉服务（模拟空闲卸载）。
#[cfg(test)]
pub(crate) fn stop_for_eval() {
    if let Some(s) = SHARED.get() {
        s.stop("eval");
    }
}

/// 一次请求期间占着服务（不被空闲卸载）。
pub struct LocalUse(Option<Arc<Shared>>);

impl Drop for LocalUse {
    fn drop(&mut self) {
        if let Some(s) = self.0.take() {
            s.touch();
            s.in_use.fetch_sub(1, Ordering::SeqCst);
        }
    }
}

/// 请求要用的服务商：「本机内置」换成真实地址和密钥，其他原样返回。
pub struct Resolved {
    pub provider: PostProcessProvider,
    api_key: Option<String>,
    _use: LocalUse,
}

impl Resolved {
    /// 本机内置用这次启动的密钥，其他服务商用设置里的。
    pub fn api_key(&self, settings: &AppSettings) -> String {
        self.api_key.clone().unwrap_or_else(|| {
            settings
                .post_process_api_keys
                .get(&self.provider.id)
                .cloned()
                .unwrap_or_default()
        })
    }
}

/// 发请求前调用。「本机内置」时按需启动（会等到模型加载完），失败返回错误，调用方退回原文。
pub async fn resolve(
    provider: PostProcessProvider,
    settings: &AppSettings,
) -> Result<Resolved, String> {
    if !is_local(&provider.id) {
        return Ok(Resolved {
            provider,
            api_key: None,
            _use: LocalUse(None),
        });
    }
    let shared = SHARED
        .get()
        .cloned()
        .ok_or_else(|| "built-in LLM is not initialized".to_string())?;
    let model = selected_model(settings).ok_or_else(|| "no built-in model selected".to_string())?;
    shared.in_use.fetch_add(1, Ordering::SeqCst);
    let guard = LocalUse(Some(shared.clone()));
    shared.touch();
    let (base_url, key) = {
        let s = shared.clone();
        tauri::async_runtime::spawn_blocking(move || s.ensure(model))
            .await
            .map_err(|e| format!("built-in LLM task failed: {e}"))??
    };
    Ok(Resolved {
        provider: PostProcessProvider {
            base_url,
            ..provider
        },
        api_key: Some(key),
        _use: guard,
    })
}

/// 开始录音时调用：这次输入会用到「本机内置」就先把模型加载起来，识别结束时已经就绪。
pub fn prewarm(app: &AppHandle, binding_id: &str, action_post_process: bool) {
    let Some(shared) = SHARED.get().cloned() else {
        return;
    };
    let session = super::modes::session_for(app, binding_id, action_post_process);
    if !session.post_process {
        return;
    }
    let settings = get_settings(app);
    if !is_local(&settings.post_process_provider_id) || !ready(&settings) {
        return;
    }
    let Some(model) = selected_model(&settings) else {
        return;
    };
    shared.touch();
    if shared.running() {
        return;
    }
    debug!("Prewarming the built-in LLM for {binding_id}");
    tauri::async_runtime::spawn_blocking(move || {
        if let Err(e) = shared.ensure(model) {
            debug!("Built-in LLM prewarm failed: {e}");
        }
    });
}

// ---------------------------------------------------------------------------
// 推荐、状态、下载
// ---------------------------------------------------------------------------

/// 识别模型加载后大约占的内存（MB）。Qwen3-ASR 用工作包要求里给的数，其他按文件大小估。
fn asr_memory_mb(app: &AppHandle) -> u64 {
    let id = get_settings(app).selected_model;
    let lower = id.to_ascii_lowercase();
    if lower.contains("qwen3-asr-1.7b") {
        return 2_600;
    }
    if lower.contains("qwen3-asr-0.6b") {
        return 1_300;
    }
    app.try_state::<Arc<ModelManager>>()
        .and_then(|mm| mm.get_model_info(&id))
        .map(|m| m.size_mb * 5 / 4)
        .unwrap_or(1_000)
}

fn has_gpu(app: &AppHandle) -> bool {
    if get_settings(app).transcribe_accelerator == TranscribeAcceleratorSetting::Cpu {
        return false;
    }
    if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        return true; // Apple 芯片都有 Metal
    }
    if cfg!(target_os = "macos") {
        return false; // Intel Mac 的 llama-server 是纯 CPU 构建
    }
    app.try_state::<Arc<crate::managers::transcription::TranscriptionManager>>()
        .map(|tm| {
            !crate::managers::transcription::get_available_accelerators(&tm)
                .gpu_devices
                .is_empty()
        })
        .unwrap_or(false)
}

#[derive(Serialize, Debug, Clone, Type)]
pub struct LocalLlmModel {
    pub id: String,
    pub name: String,
    pub size_bytes: u64,
    pub memory_mb: u64,
    pub license: String,
    pub repo: String,
    pub downloaded: bool,
    /// 和识别模型一起放得下。
    pub fits: bool,
}

#[derive(Serialize, Debug, Clone, Type)]
pub struct LocalLlmStatus {
    /// 这个构建带了 llama-server。
    pub available: bool,
    pub models: Vec<LocalLlmModel>,
    /// 推荐的模型；`None` 是内存不够、不推荐。
    pub recommended: Option<String>,
    /// `gpu_and_memory` / `no_gpu` / `memory_for4b` / `not_enough_memory`
    pub reason: String,
    pub gpu: bool,
    pub total_memory_mb: u64,
    pub budget_mb: u64,
    pub asr_memory_mb: u64,
    /// 「本机内置」选的模型。
    pub selected: Option<String>,
    /// 当前 LLM 服务商是「本机内置」。
    pub active: bool,
    pub running: bool,
}

fn hardware(app: &AppHandle) -> catalog::Hardware {
    catalog::Hardware {
        total_memory_mb: spext_llm::system::total_memory_bytes().unwrap_or(0) / (1024 * 1024),
        gpu: has_gpu(app),
        asr_memory_mb: asr_memory_mb(app),
    }
}

fn status(app: &AppHandle) -> LocalLlmStatus {
    let settings = get_settings(app);
    let hw = hardware(app);
    let rec = catalog::recommend(&hw);
    let shared = SHARED.get();
    LocalLlmStatus {
        available: shared.is_some_and(|s| s.server_exe().is_some()),
        models: catalog::MODELS
            .iter()
            .map(|m| LocalLlmModel {
                id: m.id.into(),
                name: m.name.into(),
                size_bytes: m.size_bytes,
                memory_mb: m.memory_mb,
                license: m.license.into(),
                repo: m.repo.into(),
                downloaded: shared.is_some_and(|s| s.installed(m).is_some()),
                fits: catalog::fits(m, &hw),
            })
            .collect(),
        recommended: rec.model_id.map(str::to_string),
        reason: serde_json::to_value(rec.reason)
            .ok()
            .and_then(|v| v.as_str().map(str::to_string))
            .unwrap_or_default(),
        gpu: hw.gpu,
        total_memory_mb: hw.total_memory_mb,
        budget_mb: rec.budget_mb,
        asr_memory_mb: hw.asr_memory_mb,
        selected: selected_model(&settings).map(|m| m.id.to_string()),
        active: is_local(&settings.post_process_provider_id),
        running: shared.is_some_and(|s| s.running()),
    }
}

#[tauri::command]
#[specta::specta]
pub async fn get_local_llm_status(app: AppHandle) -> LocalLlmStatus {
    // 查 GPU 可能要起一次识别引擎的工作进程，放到阻塞线程里
    tauri::async_runtime::spawn_blocking(move || status(&app))
        .await
        .expect("local llm status task")
}

/// 选用某个已下载的模型：模型设成它，服务商切到「本机内置」。
#[tauri::command]
#[specta::specta]
pub fn use_local_llm_model(app: AppHandle, model_id: String) -> Result<(), String> {
    let model = catalog::find(&model_id).ok_or("unknown model")?;
    let shared = SHARED.get().ok_or("not initialized")?;
    if shared.installed(model).is_none() {
        return Err("model is not downloaded".into());
    }
    let mut settings = get_settings(&app);
    settings
        .post_process_models
        .insert(PROVIDER_ID.into(), model.id.into());
    settings.post_process_provider_id = PROVIDER_ID.into();
    write_settings(&app, settings);
    Ok(())
}

/// 下载完成后：「本机内置」还没选模型（或选的没下载）就选它；当前服务商没配置好就切过来。
/// 用户已经配好的服务商不动。
pub fn after_download(
    settings: &mut AppSettings,
    model: &LlmModel,
    installed: impl Fn(&LlmModel) -> bool,
) -> bool {
    let mut changed = false;
    let current_ok = selected_model(settings).is_some_and(&installed);
    if !current_ok {
        settings
            .post_process_models
            .insert(PROVIDER_ID.into(), model.id.into());
        changed = true;
    }
    if !is_local(&settings.post_process_provider_id) && !super::llm::provider_ready(settings) {
        settings.post_process_provider_id = PROVIDER_ID.into();
        changed = true;
    }
    changed
}

fn download_urls(app: &AppHandle, model: &LlmModel) -> Vec<String> {
    let mut urls = Vec::new();
    if let Some(mirror) = super::mirror::model_mirror(app) {
        urls.push(super::mirror::mirror_url(
            &mirror,
            model.repo,
            model.revision,
            model.filename,
        ));
    }
    urls.push(model.huggingface_url());
    urls
}

/// 下载模型。进度、校验、完成、失败、取消都发 Handy 模型下载的同一组事件（`model_id` 是这里的模型 id）。
#[tauri::command]
#[specta::specta]
pub async fn download_local_llm_model(app: AppHandle, model_id: String) -> Result<(), String> {
    let model = catalog::find(&model_id).ok_or("unknown model")?;
    let shared = SHARED.get().cloned().ok_or("not initialized")?;
    std::fs::create_dir_all(&shared.models_dir).map_err(|e| e.to_string())?;
    let target = shared.model_path(model);
    if shared.installed(model).is_none() {
        let token = CancellationToken::new();
        {
            let mut d = shared.downloads.lock().unwrap_or_else(|e| e.into_inner());
            if d.contains_key(model.id) {
                return Err("already downloading".into());
            }
            d.insert(model.id.into(), token.clone());
        }
        let partial = shared
            .models_dir
            .join(format!("{}.partial", model.filename));
        let emitter = app.clone();
        let id = model.id.to_string();
        let emit = move |event: HttpDownloadEvent<'_>| {
            let _ = match event {
                HttpDownloadEvent::Progress(p) => emitter.emit("model-download-progress", p),
                HttpDownloadEvent::VerificationStarted => {
                    emitter.emit("model-verification-started", &id)
                }
                HttpDownloadEvent::VerificationCompleted => {
                    emitter.emit("model-verification-completed", &id)
                }
            };
        };
        let mut result: Result<bool, String> = Err("no download source".into());
        for url in download_urls(&app, model) {
            info!("Downloading built-in LLM {} from {url}", model.id);
            match ModelManager::download_http_resumable_with_events(
                model.id,
                &url,
                &partial,
                Some(model.size_bytes),
                Some(model.sha256),
                &token,
                &emit,
            )
            .await
            {
                Ok(HttpDownloadOutcome::Completed) => {
                    result = std::fs::rename(&partial, &target)
                        .map(|_| true)
                        .map_err(|e| e.to_string());
                    break;
                }
                Ok(HttpDownloadOutcome::Cancelled) => {
                    result = Ok(false);
                    break;
                }
                Err(e) => {
                    warn!("Built-in LLM download from {url} failed: {e:#}");
                    result = Err(format!("{e:#}"));
                }
            }
        }
        shared
            .downloads
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(model.id);
        match result {
            Ok(true) => {}
            Ok(false) => {
                let _ = app.emit("model-download-cancelled", model.id);
                return Ok(());
            }
            Err(error) => {
                let _ = app.emit(
                    "model-download-failed",
                    serde_json::json!({ "model_id": model.id, "error": error }),
                );
                return Err(error);
            }
        }
    }
    let _ = app.emit("model-download-complete", model.id);
    let mut settings = get_settings(&app);
    if after_download(&mut settings, model, |m| shared.installed(m).is_some()) {
        info!(
            "Built-in LLM {} downloaded; LLM provider is now {}",
            model.id, settings.post_process_provider_id
        );
        write_settings(&app, settings);
    }
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn cancel_local_llm_download(model_id: String) {
    if let Some(shared) = SHARED.get() {
        if let Some(t) = shared
            .downloads
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&model_id)
        {
            t.cancel();
        }
    }
}

/// 删除下载的模型（在跑的先停掉）。
#[tauri::command]
#[specta::specta]
pub fn delete_local_llm_model(model_id: String) -> Result<(), String> {
    let model = catalog::find(&model_id).ok_or("unknown model")?;
    let shared = SHARED.get().ok_or("not initialized")?;
    {
        let slot = shared.slot.lock().unwrap_or_else(|e| e.into_inner());
        let running_this = slot.model_id == Some(model.id);
        drop(slot);
        if running_this {
            shared.stop("model deleted");
        }
    }
    for p in [
        shared.model_path(model),
        shared
            .models_dir
            .join(format!("{}.partial", model.filename)),
    ] {
        if p.exists() {
            std::fs::remove_file(&p).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::get_default_settings;

    fn fresh() -> AppSettings {
        let mut s = get_default_settings();
        super::super::defaults::apply_new_install_defaults(&mut s);
        s
    }

    #[test]
    fn the_provider_is_added_once_before_custom() {
        let mut s = fresh();
        s.post_process_providers.retain(|p| p.id != PROVIDER_ID);
        assert!(ensure_provider(&mut s));
        assert!(!ensure_provider(&mut s));
        let ids: Vec<_> = s
            .post_process_providers
            .iter()
            .map(|p| p.id.as_str())
            .collect();
        let local = ids.iter().position(|&i| i == PROVIDER_ID).unwrap();
        assert_eq!(ids[local + 1], "custom");
        assert_eq!(ids.iter().filter(|&&i| i == PROVIDER_ID).count(), 1);
    }

    #[test]
    fn a_tampered_provider_entry_is_repaired() {
        let mut s = fresh();
        ensure_provider(&mut s);
        let p = s
            .post_process_providers
            .iter_mut()
            .find(|p| p.id == PROVIDER_ID)
            .unwrap();
        p.base_url = "http://evil.example".into();
        p.allow_base_url_edit = true;
        assert!(ensure_provider(&mut s));
        let p = s
            .post_process_providers
            .iter()
            .find(|p| p.id == PROVIDER_ID)
            .unwrap();
        assert_eq!(p.base_url, PLACEHOLDER_URL);
        assert!(!p.allow_base_url_edit);
    }

    #[test]
    fn a_fresh_install_switches_to_the_built_in_model_after_download() {
        let mut s = fresh();
        assert!(after_download(&mut s, &catalog::QWEN35_4B, |_| true));
        assert_eq!(s.post_process_provider_id, PROVIDER_ID);
        assert_eq!(s.post_process_models[PROVIDER_ID], "qwen3.5-4b");
    }

    #[test]
    fn a_configured_provider_is_left_alone() {
        let mut s = fresh();
        s.post_process_provider_id = "custom".into();
        s.post_process_models
            .insert("custom".into(), "qwen3:8b".into());
        after_download(&mut s, &catalog::QWEN35_2B, |_| true);
        assert_eq!(s.post_process_provider_id, "custom");
        // 模型照样记下，用户切过来就能用
        assert_eq!(s.post_process_models[PROVIDER_ID], "qwen3.5-2b");
    }

    #[test]
    fn a_second_download_keeps_the_chosen_model() {
        let mut s = fresh();
        after_download(&mut s, &catalog::QWEN35_4B, |_| true);
        assert!(!after_download(&mut s, &catalog::QWEN35_2B, |_| true));
        assert_eq!(s.post_process_models[PROVIDER_ID], "qwen3.5-4b");
        // 选中的那个被删了，新下载的顶上
        assert!(after_download(&mut s, &catalog::QWEN35_2B, |m| m.id == "qwen3.5-2b"));
        assert_eq!(s.post_process_models[PROVIDER_ID], "qwen3.5-2b");
    }

    #[test]
    fn not_ready_without_initialization_or_model() {
        let mut s = fresh();
        s.post_process_provider_id = PROVIDER_ID.into();
        s.post_process_models
            .insert(PROVIDER_ID.into(), "qwen3.5-4b".into());
        assert!(!ready(&s));
        assert!(!super::super::llm::provider_ready(&s));
    }

    #[test]
    fn other_providers_pass_through_resolve() {
        let s = fresh();
        let p = s.active_post_process_provider().cloned().unwrap();
        let r = tauri::async_runtime::block_on(resolve(p.clone(), &s)).unwrap();
        assert_eq!(r.provider.base_url, p.base_url);
    }

    #[test]
    fn resolving_the_local_provider_without_a_model_fails() {
        let mut s = fresh();
        ensure_provider(&mut s);
        let p = s
            .post_process_providers
            .iter()
            .find(|p| p.id == PROVIDER_ID)
            .cloned()
            .unwrap();
        assert!(tauri::async_runtime::block_on(resolve(p, &s)).is_err());
    }
}
