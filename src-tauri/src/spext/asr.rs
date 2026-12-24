//! 线上识别：服务商配置、每次输入用本地还是线上、发请求、失败时退回本地。
//!
//! 接在「一段录音 → `Transcription`」这一层：Handy 的 `tm.transcribe_recording`（听写）和
//! `tm.transcribe_in_chunks`（历史里重试、转写文件）这两个调用处换成这里的 [`transcribe`] 和
//! [`retranscribe`]。上层的校正、粘贴、历史拿到的仍是同一个 `Transcription`，不关心文本从哪来。
//! 纯逻辑（识别方式的解析、编码、请求体、结果解析）在 `spext_core::asr`。设计见 docs/m1.md 工作包 6。
//!
//! 设置存在设置文件的独立键 `spext_asr` 下，不改 Handy 的 `AppSettings`。API 密钥和 Handy 的
//! LLM 密钥一样类型是 `SecretMap`（日志、Debug 输出里打码）；Key 本身存系统安全存储，设置文件里是空串（M7，见 `spext::secrets`）。

use crate::audio_toolkit::text::OutputLanguageEvidence;
use crate::language_detection::{LanguageDecision, LanguageSource};
use crate::managers::model::ModelManager;
use crate::managers::transcription::{Transcription, TranscriptionManager};
use crate::notices::{Notice, NoticeCode, NoticeSource};
use crate::settings::{self, AppSettings, SecretMap};
use crate::tray_i18n::TrayStrings;
use log::{debug, info, warn};
use serde::{Deserialize, Serialize};
use specta::Type;
use spext_core::asr::{self as core, AsrError, AudioFormat, Route, Transcript};
use spext_core::gateway;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

const STORE_KEY: &str = "spext_asr";
/// 悬浮窗的「线上」标识：开始录音时发服务商名，本地识别发 `null`。
pub const OVERLAY_EVENT: &str = "spext-overlay-asr";

pub const DEFAULT_TIMEOUT_SECS: u32 = 10;
pub const MIN_TIMEOUT_SECS: u32 = 2;
pub const MAX_TIMEOUT_SECS: u32 = 120;
/// 连不上的服务马上失败，不用等满整个超时。
const CONNECT_TIMEOUT: Duration = Duration::from_secs(4);
/// 「测试连接」上传的静音长度。
const TEST_CLIP_SECS: f32 = 1.0;

// ---------------------------------------------------------------------------
// 设置

/// 服务商的接口类型。国内厂商的流式接口以后加在这里（见 docs/m1.md 工作包 6「国内厂商的流式接口」）。
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Type, Default)]
#[serde(rename_all = "snake_case")]
pub enum AsrProviderKind {
    /// OpenAI 兼容的转写接口。
    #[default]
    OpenaiCompatible,
    /// 自建识别翻译服务（`spext_core::gateway`）：设成默认后识别、校正、翻译都由它做，见 `spext::gateway`。
    Gateway,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Type, Default)]
#[serde(rename_all = "snake_case")]
pub enum AsrAudioFormat {
    #[default]
    Flac,
    Wav,
}

impl From<AsrAudioFormat> for AudioFormat {
    fn from(f: AsrAudioFormat) -> Self {
        match f {
            AsrAudioFormat::Flac => AudioFormat::Flac,
            AsrAudioFormat::Wav => AudioFormat::Wav,
        }
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Type)]
pub struct AsrProvider {
    /// 新建时传空串，由后端生成。
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub kind: AsrProviderKind,
    /// 例如 `https://api.groq.com/openai/v1`，后面自动接 `/audio/transcriptions`。
    pub base_url: String,
    /// 自建服务不用填。
    pub model: String,
    /// `None` 跟随 Handy 的识别语言（`auto` 时不传）。
    #[serde(default)]
    pub language: Option<String>,
    /// 传给接口的 `prompt`（Whisper 用它偏向某些词和写法）。
    #[serde(default)]
    pub prompt: String,
    /// 把 Handy 的自定义词表拼进 `prompt`。
    #[serde(default = "default_true")]
    pub send_custom_words: bool,
    #[serde(default)]
    pub audio_format: AsrAudioFormat,
    #[serde(default = "default_timeout")]
    pub timeout_secs: u32,
}

fn default_true() -> bool {
    true
}

fn default_timeout() -> u32 {
    DEFAULT_TIMEOUT_SECS
}

fn empty_secrets() -> SecretMap {
    serde_json::from_str("{}").expect("an empty JSON object is a valid SecretMap")
}

#[derive(Serialize, Deserialize, Clone, Type)]
pub struct AsrSettings {
    /// 全局默认的识别方式：`"local"` 或 `"online:<id>"`。
    #[serde(default = "default_route")]
    pub default_route: String,
    #[serde(default)]
    pub providers: Vec<AsrProvider>,
    /// 服务商 id → API 密钥（同 Handy 的 `post_process_api_keys`）。
    #[serde(default = "empty_secrets")]
    pub(crate) api_keys: SecretMap,
    /// 同意「音频会发给所配置的线上服务」的时间（毫秒）；`None` 时线上识别一律不生效。
    #[serde(default)]
    pub consented_at: Option<i64>,
}

fn default_route() -> String {
    core::LOCAL.to_string()
}

impl Default for AsrSettings {
    fn default() -> Self {
        Self {
            default_route: default_route(),
            providers: Vec::new(),
            api_keys: empty_secrets(),
            consented_at: None,
        }
    }
}

impl std::fmt::Debug for AsrSettings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AsrSettings")
            .field("default_route", &self.default_route)
            .field("providers", &self.providers)
            .field("api_keys", &self.api_keys)
            .field("consented_at", &self.consented_at)
            .finish()
    }
}

impl AsrSettings {
    fn provider(&self, id: &str) -> Option<&AsrProvider> {
        self.providers.iter().find(|p| p.id == id)
    }

    pub(crate) fn api_key(&self, id: &str) -> String {
        self.api_keys.get(id).cloned().unwrap_or_default()
    }

    /// 启用了的自建服务：默认识别方式选的是它，并且同意过上传。
    pub(crate) fn gateway(&self) -> Option<&AsrProvider> {
        self.consented_at?;
        match core::parse_route(Some(&self.default_route))? {
            Route::Online(id) => self
                .provider(&id)
                .filter(|p| p.kind == AsrProviderKind::Gateway),
            Route::Local => None,
        }
    }

    /// 这次输入的识别方式（见 `spext_core::asr::resolve`）。启用了自建服务时所有模式都用它，
    /// 模式里以前选的本地模型或别的服务商不再生效。
    fn route(&self, mode_choice: Option<&str>) -> Route {
        core::resolve(
            mode_choice.filter(|_| self.gateway().is_none()),
            Some(&self.default_route),
            |id| self.provider(id).is_some(),
            self.consented_at.is_some(),
        )
    }
}

fn lock() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn load(app: &AppHandle) -> AsrSettings {
    let Ok(store) = super::settings_store(app) else {
        return AsrSettings::default();
    };
    let mut settings: AsrSettings = store
        .get(STORE_KEY)
        .and_then(|v| {
            serde_json::from_value(v)
                .map_err(|e| warn!("Invalid online recognition settings, using defaults: {e}"))
                .ok()
        })
        .unwrap_or_default();
    // Key 在系统安全存储里（M7，见 spext::secrets）；老版本留下的明文顺便搬走
    if super::secrets::fill_asr(&mut settings.api_keys) {
        if let Err(e) = save(app, &settings) {
            warn!("Moving online recognition keys to secure storage failed: {e}");
        }
    }
    settings
}

fn save(app: &AppHandle, settings: &AsrSettings) -> Result<(), String> {
    let store = super::settings_store(app)?;
    let mut disk = settings.clone();
    *disk.api_keys = super::secrets::stash_asr(&settings.api_keys);
    let value = serde_json::to_value(&disk).map_err(|e| e.to_string())?;
    store.set(STORE_KEY, value);
    store
        .save()
        .map_err(|e| format!("Failed to save online recognition settings: {e}"))
}

/// 用户在界面里改了设置：存盘，并更新托盘（启用自建服务后不再列本地模型）。
/// 不放进 [`save`]：托盘更新时又会读这份设置。
fn save_and_refresh(app: &AppHandle, settings: &AsrSettings) -> Result<(), String> {
    save(app, settings)?;
    crate::tray::update_tray_menu(app);
    Ok(())
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// 检查并整理用户填的服务商。
fn normalize(mut p: AsrProvider) -> Result<AsrProvider, String> {
    p.name = p.name.trim().chars().take(40).collect();
    p.base_url = p.base_url.trim().trim_end_matches('/').to_string();
    p.model = p.model.trim().to_string();
    p.prompt = p.prompt.trim().to_string();
    p.language = p
        .language
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty());
    p.timeout_secs = p.timeout_secs.clamp(MIN_TIMEOUT_SECS, MAX_TIMEOUT_SECS);
    if p.name.is_empty() {
        return Err("name-required".into());
    }
    let url = reqwest::Url::parse(&p.base_url).map_err(|_| "invalid-url".to_string())?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        return Err("invalid-url".into());
    }
    if p.model.is_empty() && p.kind != AsrProviderKind::Gateway {
        return Err("model-required".into());
    }
    Ok(p)
}

fn upsert_in(
    settings: &mut AsrSettings,
    provider: AsrProvider,
    api_key: Option<String>,
) -> Result<AsrProvider, String> {
    let mut provider = normalize(provider)?;
    if provider.id.is_empty() {
        provider.id = format!("asr_{}", uuid::Uuid::now_v7().simple());
        settings.providers.push(provider.clone());
    } else {
        let slot = settings
            .providers
            .iter_mut()
            .find(|p| p.id == provider.id)
            .ok_or_else(|| format!("Provider '{}' not found", provider.id))?;
        *slot = provider.clone();
    }
    if let Some(key) = api_key {
        settings
            .api_keys
            .insert(provider.id.clone(), key.trim().to_string());
    }
    Ok(provider)
}

fn delete_in(settings: &mut AsrSettings, id: &str) {
    settings.providers.retain(|p| p.id != id);
    settings.api_keys.remove(id);
    if core::parse_route(Some(&settings.default_route)) == Some(Route::Online(id.to_string())) {
        settings.default_route = default_route();
    }
}

fn set_default_in(settings: &mut AsrSettings, route: &str) -> Result<(), String> {
    match core::parse_route(Some(route)) {
        Some(Route::Local) => {}
        Some(Route::Online(id)) => {
            if settings.provider(&id).is_none() {
                return Err(format!("Provider '{id}' not found"));
            }
            if settings.consented_at.is_none() {
                return Err("consent-required".into());
            }
        }
        None => return Err(format!("Invalid recognition route '{route}'")),
    }
    settings.default_route = route.to_string();
    Ok(())
}

// ---------------------------------------------------------------------------
// 命令

#[tauri::command]
#[specta::specta]
pub fn get_asr_settings(app: AppHandle) -> AsrSettings {
    load(&app)
}

/// 新建（`id` 为空）或修改服务商；`api_key` 为 `None` 时不动已存的密钥。
#[tauri::command]
#[specta::specta]
pub fn save_asr_provider(
    app: AppHandle,
    provider: AsrProvider,
    api_key: Option<String>,
) -> Result<AsrProvider, String> {
    let _guard = lock();
    let mut settings = load(&app);
    let cleared = api_key.as_deref().is_some_and(|k| k.trim().is_empty());
    let saved = upsert_in(&mut settings, provider, api_key)?;
    if cleared {
        super::secrets::forget_asr_key(&saved.id);
    }
    save_and_refresh(&app, &settings)?;
    Ok(saved)
}

/// 删除服务商和它的密钥。全局默认用的是它时改回本地；模式里引用它的按跟随全局处理。
#[tauri::command]
#[specta::specta]
pub fn delete_asr_provider(app: AppHandle, id: String) -> Result<(), String> {
    let _guard = lock();
    let mut settings = load(&app);
    delete_in(&mut settings, &id);
    super::secrets::forget_asr_key(&id);
    save_and_refresh(&app, &settings)
}

/// 设全局默认的识别方式。选线上服务商前必须已经同意过（`set_asr_consent`）。
#[tauri::command]
#[specta::specta]
pub fn set_asr_default_route(app: AppHandle, route: String) -> Result<(), String> {
    let _guard = lock();
    let mut settings = load(&app);
    set_default_in(&mut settings, &route)?;
    save_and_refresh(&app, &settings)
}

/// 用户在说明里点了「启用」：之后线上识别才会生效。
#[tauri::command]
#[specta::specta]
pub fn set_asr_consent(app: AppHandle) -> Result<i64, String> {
    let _guard = lock();
    let mut settings = load(&app);
    let at = *settings.consented_at.get_or_insert_with(now_ms);
    save_and_refresh(&app, &settings)?;
    Ok(at)
}

#[derive(Serialize, Deserialize, Debug, Clone, Type)]
pub struct AsrTestResult {
    pub latency_ms: u64,
    pub text: String,
    /// 上传了多少字节（看压缩效果）。
    pub bytes: u64,
}

/// 「测试连接」：用界面里还没保存的配置上传 1 秒静音，看能不能拿到结果。
/// 返回的错误以原因代码开头（`timeout: ...`），前端据此翻译。
#[tauri::command]
#[specta::specta]
pub async fn test_asr_provider(
    app: AppHandle,
    provider: AsrProvider,
    api_key: Option<String>,
) -> Result<AsrTestResult, String> {
    let mut provider = normalize(provider)?;
    provider.send_custom_words = false;
    let api_key = match api_key {
        Some(key) => key,
        None => load(&app).api_key(&provider.id),
    };
    let plan = OnlinePlan::new(provider, api_key, &settings::get_settings(&app));
    let silence = vec![0.0f32; (TEST_CLIP_SECS * core::SAMPLE_RATE as f32) as usize];
    let started = Instant::now();
    let (bytes, result) = request(&plan, &silence).await;
    let latency_ms = started.elapsed().as_millis() as u64;
    result
        .map(|t| AsrTestResult {
            latency_ms,
            text: t.text,
            bytes: bytes as u64,
        })
        .map_err(|e| format!("{}: {e}", e.reason()))
}

// ---------------------------------------------------------------------------
// 一次输入

/// 一次线上识别用到的全部配置（开始录音时定下来，松开后用）。
#[derive(Debug, Clone)]
pub(crate) struct OnlinePlan {
    pub provider: AsrProvider,
    api_key: String,
    request: core::TranscriptionRequest,
}

impl OnlinePlan {
    pub(crate) fn new(provider: AsrProvider, api_key: String, app_settings: &AppSettings) -> Self {
        let request = core::TranscriptionRequest {
            model: provider.model.clone(),
            language: core::language_param(
                provider.language.as_deref(),
                &app_settings.selected_language,
            ),
            prompt: core::build_prompt(
                &provider.prompt,
                &app_settings.custom_words,
                provider.send_custom_words,
            ),
        };
        Self {
            provider,
            api_key,
            request,
        }
    }
}

/// 开始录音时定下的识别方式，松开时取走。同一时间只有一次录音。
static ACTIVE: Mutex<Option<(String, Option<OnlinePlan>)>> = Mutex::new(None);

fn plan_for(app: &AppHandle, binding_id: &str) -> Option<OnlinePlan> {
    let asr = load(app);
    let mode_choice = super::modes::load(app)
        .into_iter()
        .find(|m| m.id == binding_id)
        .and_then(|m| m.model);
    plan_for_route(&asr, mode_choice.as_deref(), &settings::get_settings(app))
}

fn plan_for_route(
    asr: &AsrSettings,
    mode_choice: Option<&str>,
    app_settings: &AppSettings,
) -> Option<OnlinePlan> {
    match asr.route(mode_choice) {
        Route::Local => None,
        Route::Online(id) => {
            let provider = asr.provider(&id)?.clone();
            Some(OnlinePlan::new(provider, asr.api_key(&id), app_settings))
        }
    }
}

/// 给 `TranscribeAction::start` 用：这次输入是否走线上识别。
///
/// 走线上时 Handy 不检查、不加载本地模型，也不开边录边解码。这里同时告诉悬浮窗显示「线上」标识，
/// 并在后台预热到服务商的连接（TLS 握手在说话时做完）。
pub fn begin(app: &AppHandle, binding_id: &str) -> bool {
    let plan = plan_for(app, binding_id);
    let name = plan.as_ref().map(|p| p.provider.name.clone());
    if let Err(e) = app.emit_to("recording_overlay", OVERLAY_EVENT, name) {
        debug!("Failed to send the recognition route to the overlay: {e}");
    }
    if let Some(plan) = &plan {
        info!(
            "Online recognition for this dictation: {} ({})",
            plan.provider.name, plan.provider.model
        );
        let plan = plan.clone();
        tauri::async_runtime::spawn(async move { warm_up(&plan).await });
    }
    let online = plan.is_some();
    *ACTIVE.lock().unwrap_or_else(|e| e.into_inner()) = Some((binding_id.to_string(), plan));
    online
}

/// 说话的时候先把连接建好。自建服务闲久了会休眠，带上密钥真的请求一次才叫得醒它。
async fn warm_up(plan: &OnlinePlan) {
    let provider = &plan.provider;
    let Ok(client) = client() else {
        return;
    };
    let request = match provider.kind {
        AsrProviderKind::Gateway => client
            .get(gateway::models_url(&provider.base_url))
            .bearer_auth(plan.api_key.trim())
            .timeout(Duration::from_secs(provider.timeout_secs.into())),
        AsrProviderKind::OpenaiCompatible => client
            .head(core::endpoint(&provider.base_url))
            .timeout(CONNECT_TIMEOUT),
    };
    let _ = request.send().await;
}

/// 开始录音时定下的计划；没有（或不是这个 binding 的）就现在重新定。
fn take_plan(app: &AppHandle, binding_id: &str) -> Option<OnlinePlan> {
    match ACTIVE.lock().unwrap_or_else(|e| e.into_inner()).take() {
        Some((id, plan)) if id == binding_id => plan,
        _ => plan_for(app, binding_id),
    }
}

pub(super) fn client() -> Result<&'static reqwest::Client, AsrError> {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    if let Some(client) = CLIENT.get() {
        return Ok(client);
    }
    let client = reqwest::Client::builder()
        .connect_timeout(CONNECT_TIMEOUT)
        .pool_idle_timeout(Duration::from_secs(90))
        .tcp_keepalive(Duration::from_secs(30))
        .user_agent(super::HTTP_USER_AGENT)
        .build()
        .map_err(|e| AsrError::Connect(e.to_string()))?;
    Ok(CLIENT.get_or_init(|| client))
}

pub(super) fn classify(e: reqwest::Error) -> AsrError {
    if e.is_timeout() {
        AsrError::Timeout
    } else if e.is_connect() || e.is_request() {
        AsrError::Connect(without_url(&e))
    } else {
        AsrError::BadResponse(without_url(&e))
    }
}

/// reqwest 的错误信息里带完整地址（可能含查询参数里的密钥），只留错误本身。
fn without_url(e: &reqwest::Error) -> String {
    use std::error::Error;
    let mut message = e.to_string();
    if let Some(url) = e.url() {
        message = message.replace(url.as_str(), "<url>");
    }
    match e.source() {
        Some(source) => format!("{message} ({source})"),
        None => message,
    }
}

/// 发一次转写请求。返回上传的字节数和结果。
pub(crate) async fn request(
    plan: &OnlinePlan,
    samples: &[f32],
) -> (usize, Result<Transcript, AsrError>) {
    let provider = &plan.provider;
    let is_gateway = provider.kind == AsrProviderKind::Gateway;
    if provider.base_url.is_empty() || (provider.model.is_empty() && !is_gateway) {
        return (0, Err(AsrError::NotConfigured));
    }
    let (audio, format) = core::encode(samples, provider.audio_format.into());
    let audio_secs = samples.len() as f32 / core::SAMPLE_RATE as f32;
    let (url, timeout, content_type, body) = if is_gateway {
        // 自建服务直接收音频
        (
            gateway::transcribe_url(&provider.base_url),
            gateway::timeout(provider.timeout_secs, audio_secs),
            format.mime().to_string(),
            audio,
        )
    } else {
        let boundary = format!("spext-{}", uuid::Uuid::now_v7().simple());
        let form = core::multipart(&boundary, &plan.request.fields(), format, &audio);
        (
            core::endpoint(&provider.base_url),
            core::timeout(provider.timeout_secs, audio_secs),
            form.content_type,
            form.body,
        )
    };
    let size = body.len();
    let client = match client() {
        Ok(c) => c,
        Err(e) => return (size, Err(e)),
    };
    let mut builder = client
        .post(url)
        .timeout(timeout)
        .header(reqwest::header::CONTENT_TYPE, content_type)
        .body(body);
    if !plan.api_key.trim().is_empty() {
        builder = builder.bearer_auth(plan.api_key.trim());
    }
    let started = Instant::now();
    let result = async {
        let response = builder.send().await.map_err(classify)?;
        let status = response.status().as_u16();
        let text = response.text().await.map_err(classify)?;
        if is_gateway {
            gateway::parse_transcript(status, &text)
        } else {
            core::parse_response(status, &text).map(Transcript::from)
        }
    }
    .await;
    debug!(
        "Online recognition: {} bytes of {} for {:.1}s of audio in {:?} -> {}",
        size,
        format.as_str(),
        audio_secs,
        started.elapsed(),
        match &result {
            Ok(_) => "ok".to_string(),
            Err(e) => e.to_string(),
        }
    );
    (size, result)
}

/// 历史里记下的识别方式。
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Type)]
pub struct AsrRecord {
    /// 文本是谁给的：`"local"` 或 `"online"`（线上失败且没有退回时也是 `"online"`）。
    pub engine: String,
    /// 用了（或试了）哪个线上服务商。
    pub provider: Option<String>,
    /// 模型名：线上的是服务商配置里的模型，本地的是 Handy 的模型 id。
    pub model: Option<String>,
    /// 线上失败的原因代码（`spext_core::asr::AsrError::reason`）。
    pub error: Option<String>,
    /// 线上请求用时。
    pub latency_ms: Option<u64>,
}

impl AsrRecord {
    fn local(model: &str) -> Self {
        Self {
            engine: "local".into(),
            provider: None,
            model: (!model.is_empty()).then(|| model.to_string()),
            error: None,
            latency_ms: None,
        }
    }
}

/// 线上识别失败、本地也没有模型可用。`actions.rs` 据此换成「线上识别失败」的提示。
#[derive(Debug)]
pub struct OnlineFailed {
    pub provider: String,
    pub error: AsrError,
}

impl std::fmt::Display for OnlineFailed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Online recognition ({}) failed: {}",
            self.provider, self.error
        )
    }
}

impl std::error::Error for OnlineFailed {}

/// 一次识别的结果和记录。
pub(crate) struct Run<T> {
    pub result: anyhow::Result<T>,
    pub record: AsrRecord,
    /// 线上失败、已退回本地：粘贴后给用户的提示。
    pub fell_back: Option<(String, AsrError)>,
}

/// 线上识别一段录音；失败时本地有模型就用 `local` 识别同一段录音，没有就报 [`OnlineFailed`]。
pub(crate) async fn run_online<T>(
    plan: &OnlinePlan,
    samples: Vec<f32>,
    local_model: Option<String>,
    finish_online: impl FnOnce(Transcript) -> T,
    local: impl FnOnce(Vec<f32>) -> anyhow::Result<T>,
) -> Run<T> {
    let started = Instant::now();
    let (_, result) = request(plan, &samples).await;
    let latency_ms = Some(started.elapsed().as_millis() as u64);
    let provider = plan.provider.name.clone();
    let model = Some(plan.provider.model.clone()).filter(|m| !m.is_empty());
    match result {
        Ok(transcript) => Run {
            result: Ok(finish_online(transcript)),
            record: AsrRecord {
                engine: "online".into(),
                provider: Some(provider),
                model,
                error: None,
                latency_ms,
            },
            fell_back: None,
        },
        Err(error) => {
            warn!("Online recognition ({provider}) failed: {error}");
            match local_model {
                Some(model) => {
                    info!("Falling back to the local model {model}");
                    Run {
                        result: local(samples),
                        record: AsrRecord {
                            engine: "local".into(),
                            provider: Some(provider.clone()),
                            model: Some(model),
                            error: Some(error.reason().into()),
                            latency_ms,
                        },
                        fell_back: Some((provider, error)),
                    }
                }
                None => Run {
                    record: AsrRecord {
                        engine: "online".into(),
                        provider: Some(provider.clone()),
                        model,
                        error: Some(error.reason().into()),
                        latency_ms,
                    },
                    result: Err(anyhow::Error::new(OnlineFailed { provider, error })),
                    fell_back: None,
                },
            }
        }
    }
}

/// 本地有没有能用的模型（选中了、已下载）。
fn local_model(app: &AppHandle) -> Option<String> {
    let selected = settings::get_settings(app).selected_model;
    if selected.is_empty() {
        return None;
    }
    app.state::<Arc<ModelManager>>()
        .get_model_path(&selected)
        .ok()
        .map(|_| selected)
}

/// 线上识别的文本和本地的一样过 Handy 的整理（简繁转换、自定义词、口头禅、空白）和 SPEXT 规则层。
/// 服务顺带给的整理稿也这样过一遍，记下来给「听写并校正」和语音翻译用（见 `spext::gateway`）。
fn finish_online(
    transcript: Transcript,
    plan: &OnlinePlan,
    app_settings: &AppSettings,
) -> Transcription {
    let language = plan.request.language.clone();
    let evidence = match &language {
        Some(lang) => OutputLanguageEvidence::UserSelected(lang.clone()),
        None => OutputLanguageEvidence::Unknown,
    };
    let clean = |text| {
        crate::managers::transcription::post_process_transcription_text(
            text,
            app_settings,
            false,
            &evidence,
            &[],
        )
    };
    let text = clean(transcript.text);
    if let Some(polished) = transcript.polished {
        super::gateway::remember(&text, clean(polished));
    }
    Transcription {
        text,
        language: language.map(|l| LanguageDecision {
            language: Some(l),
            source: LanguageSource::Selected,
        }),
    }
}

/// 听写松开后的识别结果。
pub struct Transcribed {
    pub result: anyhow::Result<Transcription>,
    /// 退回本地时，粘贴成功后显示的提示。
    pub notice: Option<Notice>,
}

/// 给 `TranscribeAction::stop` 用，代替 `tm.transcribe_recording(samples)`。
///
/// 本地识别时就是原来的调用；线上识别时上传整段录音，失败了按 [`run_online`] 退回本地或报错。
/// 识别方式记进历史（`file_name` 是这条录音在历史里的文件名）。
pub async fn transcribe(
    app: &AppHandle,
    tm: &Arc<TranscriptionManager>,
    binding_id: &str,
    file_name: &str,
    samples: Vec<f32>,
) -> Transcribed {
    let Some(plan) = take_plan(app, binding_id) else {
        let result = tm.transcribe_recording(samples);
        let model = tm
            .get_current_model()
            .unwrap_or_else(|| settings::get_settings(app).selected_model);
        super::history::record_asr(app, file_name, &AsrRecord::local(&model));
        return Transcribed {
            result,
            notice: None,
        };
    };
    if core::is_silent(&samples) {
        info!("Recording is silent; not uploading it for online recognition");
        return Transcribed {
            result: Ok(Transcription {
                text: String::new(),
                language: None,
            }),
            notice: None,
        };
    }
    let app_settings = settings::get_settings(app);
    let run = run_online(
        &plan,
        samples,
        local_model(app),
        |text| finish_online(text, &plan, &app_settings),
        |samples| {
            // 线上时没有加载本地模型，现在加载（识别会等加载完）。
            tm.initiate_model_load(true);
            tm.transcribe_recording(samples)
        },
    )
    .await;
    super::history::record_asr(app, file_name, &run.record);
    Transcribed {
        result: run.result,
        notice: run.fell_back.map(|(provider, error)| {
            Notice::new(NoticeCode::OnlineAsrFallback, NoticeSource::Dictation)
                .with_detail(format!("{provider}: {error}"))
        }),
    }
}

/// 给历史里重试、转写文件用，代替 `tm.transcribe_in_chunks(samples, ..)`。
///
/// 按那条记录的模式现在的识别方式（没有模式的按全局默认）：线上先试，失败且本地有模型就用 `local`。
pub fn retranscribe(
    app: &AppHandle,
    file_name: &str,
    samples: Vec<f32>,
    local: impl FnOnce(Vec<f32>) -> anyhow::Result<Option<Transcription>>,
) -> anyhow::Result<Option<Transcription>> {
    let asr = load(app);
    let app_settings = settings::get_settings(app);
    let mode_choice = super::history::mode_of(app, file_name).and_then(|mode_id| {
        super::modes::load(app)
            .into_iter()
            .find(|m| m.id == mode_id)
            .and_then(|m| m.model)
    });
    let Some(plan) = plan_for_route(&asr, mode_choice.as_deref(), &app_settings) else {
        let result = local(samples);
        if matches!(result, Ok(Some(_))) {
            super::history::record_asr(
                app,
                file_name,
                &AsrRecord::local(&app_settings.selected_model),
            );
        }
        return result;
    };
    let run = tauri::async_runtime::block_on(run_online(
        &plan,
        samples,
        local_model(app),
        |text| Some(finish_online(text, &plan, &app_settings)),
        local,
    ));
    if !matches!(run.result, Ok(None)) {
        super::history::record_asr(app, file_name, &run.record);
    }
    run.result
}

/// 给 `actions.rs` 里识别失败的提示用：线上失败且没有本地模型时换成「线上识别失败」。
pub fn failure_notice(err: &anyhow::Error) -> Notice {
    match err.downcast_ref::<OnlineFailed>() {
        Some(failed) => Notice::new(NoticeCode::OnlineAsrFailed, NoticeSource::Dictation)
            .with_detail(format!("{}: {}", failed.provider, failed.error)),
        None => Notice::new(NoticeCode::TranscriptionFailed, NoticeSource::Dictation)
            .with_detail(err.to_string()),
    }
}

/// 托盘菜单里两个新提示的标题。托盘文字由 build.rs 从上游的翻译文件生成，SPEXT 不改那些文件，
/// 所以按当前托盘文字是不是中文挑中英文。
pub fn tray_title(code: NoticeCode, strings: &TrayStrings) -> &'static str {
    let chinese = ["zh", "zh-TW"].into_iter().any(|locale| {
        crate::tray_i18n::get_tray_translations(Some(locale.to_string())).transcription_failed_title
            == strings.transcription_failed_title
    });
    match (code, chinese) {
        (NoticeCode::OnlineAsrFallback, true) => "线上识别失败，已用本地识别",
        (NoticeCode::OnlineAsrFallback, false) => "Used Local Recognition",
        (_, true) => "线上识别失败",
        (_, false) => "Online Recognition Failed",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::mpsc;

    /// 本地的模拟服务：收一个请求，按 `reply` 回复（`None` 不回复，用来测超时）。
    /// 返回地址和收到的原始请求。
    fn mock(
        reply: Option<(u16, &'static str)>,
        delay: Duration,
    ) -> (String, mpsc::Receiver<Vec<u8>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let Ok((mut stream, _)) = listener.accept() else {
                return;
            };
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut request = Vec::new();
            let mut buf = [0u8; 65536];
            loop {
                let n = stream.read(&mut buf).unwrap_or(0);
                if n == 0 {
                    break;
                }
                request.extend_from_slice(&buf[..n]);
                if let Some(end) = find(&request, b"\r\n\r\n") {
                    let head = String::from_utf8_lossy(&request[..end]).to_lowercase();
                    let len = head
                        .lines()
                        .find_map(|l| l.strip_prefix("content-length:"))
                        .and_then(|v| v.trim().parse::<usize>().ok())
                        .unwrap_or(0);
                    if request.len() >= end + 4 + len {
                        break;
                    }
                }
            }
            let _ = tx.send(request);
            std::thread::sleep(delay);
            match reply {
                Some((status, body)) => {
                    let response = format!(
                        "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = stream.write_all(response.as_bytes());
                }
                None => std::thread::sleep(Duration::from_secs(10)),
            }
        });
        (format!("http://{addr}/v1"), rx)
    }

    fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
        hay.windows(needle.len()).position(|w| w == needle)
    }

    fn provider(base_url: &str) -> AsrProvider {
        AsrProvider {
            id: "p1".into(),
            name: "Mock".into(),
            kind: AsrProviderKind::OpenaiCompatible,
            base_url: base_url.into(),
            model: "whisper-large-v3-turbo".into(),
            language: None,
            prompt: "简体中文。".into(),
            send_custom_words: true,
            audio_format: AsrAudioFormat::Flac,
            timeout_secs: 2,
        }
    }

    fn app_settings() -> AppSettings {
        let mut s = settings::get_default_settings();
        s.selected_language = "zh".into();
        s.custom_words = vec!["Tauri".into(), "SPEXT".into()];
        s
    }

    fn plan(base_url: &str, key: &str) -> OnlinePlan {
        OnlinePlan::new(provider(base_url), key.into(), &app_settings())
    }

    fn speech() -> Vec<f32> {
        (0..16_000).map(|i| 0.2 * (i as f32 * 0.05).sin()).collect()
    }

    /// 线上失败时 `run_online` 退回的「本地识别」。
    fn local_ok(_: Vec<f32>) -> anyhow::Result<String> {
        Ok("local text".into())
    }

    #[tokio::test]
    async fn the_request_is_an_openai_transcription_upload() {
        let (base, rx) = mock(Some((200, r#"{"text":"你好 SPEXT"}"#)), Duration::ZERO);
        let (size, result) = request(&plan(&base, "sk-test"), &speech()).await;
        assert_eq!(result.unwrap().text, "你好 SPEXT");
        let raw = rx.recv().unwrap();
        let head_end = find(&raw, b"\r\n\r\n").unwrap();
        let head = String::from_utf8_lossy(&raw[..head_end]);
        assert!(
            head.starts_with("POST /v1/audio/transcriptions HTTP/1.1"),
            "{head}"
        );
        assert!(head.contains("authorization: Bearer sk-test"), "{head}");
        assert!(head.contains("content-type: multipart/form-data; boundary=spext-"));
        let body = &raw[head_end + 4..];
        assert_eq!(body.len(), size);
        let text = String::from_utf8_lossy(body);
        assert!(text.contains("name=\"model\"\r\n\r\nwhisper-large-v3-turbo\r\n"));
        assert!(text.contains("name=\"response_format\"\r\n\r\njson\r\n"));
        assert!(text.contains("name=\"language\"\r\n\r\nzh\r\n"));
        assert!(text.contains("name=\"prompt\"\r\n\r\n简体中文。 Tauri, SPEXT\r\n"));
        assert!(text.contains("filename=\"audio.flac\"\r\nContent-Type: audio/flac\r\n\r\nfLaC"));
        // FLAC 比 1 秒 16 位 WAV（32 KB）小
        assert!(size < 32_000, "{size}");
    }

    #[tokio::test]
    async fn no_key_sends_no_authorization_and_wav_is_selectable() {
        let (base, rx) = mock(Some((200, r#"{"text":"ok"}"#)), Duration::ZERO);
        let mut p = plan(&base, "  ");
        p.provider.audio_format = AsrAudioFormat::Wav;
        let (_, result) = request(&p, &speech()).await;
        assert_eq!(result.unwrap().text, "ok");
        let raw = String::from_utf8_lossy(&rx.recv().unwrap()).to_string();
        assert!(!raw.to_lowercase().contains("authorization"));
        assert!(raw.contains("filename=\"audio.wav\"\r\nContent-Type: audio/wav\r\n\r\nRIFF"));
    }

    fn gateway(base_url: &str) -> AsrProvider {
        AsrProvider {
            kind: AsrProviderKind::Gateway,
            model: String::new(),
            ..provider(base_url)
        }
    }

    #[tokio::test]
    async fn a_gateway_gets_the_audio_itself_and_returns_both_texts() {
        let reply = r#"{"text":"后天开会。","result_text":"明天，不对，后天开会。","result_text_v2":"后天开会。"}"#;
        let (base, rx) = mock(Some((200, reply)), Duration::ZERO);
        let p = OnlinePlan::new(gateway(&base), "key-1".into(), &app_settings());
        let (size, result) = request(&p, &speech()).await;
        assert_eq!(
            result,
            Ok(Transcript {
                text: "明天，不对，后天开会。".into(),
                polished: Some("后天开会。".into()),
            })
        );
        let raw = rx.recv().unwrap();
        let head_end = find(&raw, b"\r\n\r\n").unwrap();
        let head = String::from_utf8_lossy(&raw[..head_end]);
        assert!(head.starts_with("POST /v1/transcribe HTTP/1.1"), "{head}");
        assert!(head.contains("authorization: Bearer key-1"), "{head}");
        assert!(head.contains("content-type: audio/flac"), "{head}");
        assert_eq!(raw.len() - head_end - 4, size);
        assert!(raw[head_end + 4..].starts_with(b"fLaC"));
    }

    #[tokio::test]
    async fn warming_up_a_gateway_reaches_the_service() {
        let (base, rx) = mock(Some((200, "{}")), Duration::ZERO);
        warm_up(&OnlinePlan::new(
            gateway(&base),
            "key-1".into(),
            &app_settings(),
        ))
        .await;
        let head = String::from_utf8_lossy(&rx.recv().unwrap()).to_string();
        assert!(head.starts_with("GET /v1/models HTTP/1.1"), "{head}");
        assert!(head.contains("authorization: Bearer key-1"), "{head}");
    }

    #[test]
    fn a_default_gateway_takes_over_every_mode() {
        let mut s = AsrSettings::default();
        let new = |p: AsrProvider| AsrProvider {
            id: String::new(),
            ..p
        };
        // 自建服务不用填模型
        let own = upsert_in(&mut s, new(gateway("http://127.0.0.1:1")), None).unwrap();
        let other = upsert_in(&mut s, new(provider("http://127.0.0.1:2/v1")), None).unwrap();
        let route = |p: &AsrProvider| format!("online:{}", p.id);
        // 没同意、不是默认：不算启用
        s.default_route = route(&own);
        assert!(s.gateway().is_none());
        s.consented_at = Some(1);
        s.default_route = route(&other);
        assert!(s.gateway().is_none());
        assert_eq!(s.route(Some("local")), Route::Local);
        assert_eq!(s.route(Some(&route(&own))), Route::Online(own.id.clone()));
        // 设成默认：模式里选的别的识别方式不再生效
        s.default_route = route(&own);
        assert_eq!(s.gateway().map(|p| p.id.as_str()), Some(own.id.as_str()));
        for choice in [None, Some("local"), Some(route(&other).as_str())] {
            assert_eq!(s.route(choice), Route::Online(own.id.clone()), "{choice:?}");
        }
    }

    #[tokio::test]
    async fn a_silent_server_times_out() {
        let (base, _rx) = mock(None, Duration::ZERO);
        let started = Instant::now();
        let (_, result) = request(&plan(&base, ""), &speech()).await;
        assert_eq!(result.unwrap_err(), AsrError::Timeout);
        // 设定 2 秒 + 1 秒录音 / 4
        assert!(
            started.elapsed() < Duration::from_secs(4),
            "{:?}",
            started.elapsed()
        );
    }

    #[tokio::test]
    async fn error_codes_are_classified() {
        for (status, body, reason) in [
            (401, r#"{"error":{"message":"Invalid API Key"}}"#, "auth"),
            (404, "Not Found", "not_found"),
            (413, "", "too_large"),
            (429, r#"{"error":{"message":"Rate limit"}}"#, "rate_limited"),
            (500, r#"{"error":"failed to read audio"}"#, "server"),
            (503, "", "server"),
            (400, r#"{"error":{"message":"bad model"}}"#, "http"),
        ] {
            let (base, _rx) = mock(Some((status, body)), Duration::ZERO);
            let (_, result) = request(&plan(&base, "k"), &speech()).await;
            assert_eq!(result.unwrap_err().reason(), reason, "{status}");
        }
    }

    #[tokio::test]
    async fn malformed_replies_are_bad_responses() {
        for body in ["<html>gateway</html>", r#"{"result":"x"}"#, r#"{"text":1}"#] {
            let (base, _rx) = mock(Some((200, body)), Duration::ZERO);
            let (_, result) = request(&plan(&base, "k"), &speech()).await;
            assert_eq!(result.unwrap_err().reason(), "bad_response", "{body}");
        }
    }

    #[tokio::test]
    async fn nothing_listening_fails_fast_as_connect() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        drop(listener);
        // 整个请求的超时放得很长，确认是连接这一步就失败，而不是等满超时
        let mut p = plan(&format!("http://{addr}/v1"), "");
        p.provider.timeout_secs = 60;
        let started = Instant::now();
        let (_, result) = request(&p, &speech()).await;
        assert_eq!(result.unwrap_err().reason(), "connect");
        // macOS / Linux 立刻被拒；Windows 对被拒的连接会重试，约 2 秒
        assert!(
            started.elapsed() < CONNECT_TIMEOUT + Duration::from_secs(1),
            "{:?}",
            started.elapsed()
        );
    }

    #[tokio::test]
    async fn success_is_recorded_as_online() {
        let (base, _rx) = mock(Some((200, r#"{"text":"hi"}"#)), Duration::ZERO);
        let p = plan(&base, "");
        let run = run_online(&p, speech(), Some("qwen3".into()), |t| t.text, local_ok).await;
        assert_eq!(run.result.unwrap(), "hi");
        assert_eq!(run.record.engine, "online");
        assert_eq!(run.record.provider.as_deref(), Some("Mock"));
        assert_eq!(run.record.error, None);
        assert!(run.record.latency_ms.is_some());
        assert!(run.fell_back.is_none());
    }

    #[tokio::test]
    async fn failure_falls_back_to_the_local_model() {
        let (base, _rx) = mock(Some((503, "")), Duration::ZERO);
        let p = plan(&base, "");
        let run = run_online(&p, speech(), Some("qwen3".into()), |t| t.text, local_ok).await;
        assert_eq!(run.result.unwrap(), "local text");
        assert_eq!(run.record.engine, "local");
        assert_eq!(run.record.model.as_deref(), Some("qwen3"));
        assert_eq!(run.record.error.as_deref(), Some("server"));
        let (provider, error) = run.fell_back.unwrap();
        assert_eq!(provider, "Mock");
        assert_eq!(error.reason(), "server");
    }

    #[tokio::test]
    async fn timeout_falls_back_too() {
        let (base, _rx) = mock(None, Duration::ZERO);
        let p = plan(&base, "");
        let run = run_online(&p, speech(), Some("qwen3".into()), |t| t.text, local_ok).await;
        assert_eq!(run.result.unwrap(), "local text");
        assert_eq!(run.record.error.as_deref(), Some("timeout"));
    }

    #[tokio::test]
    async fn failure_without_a_local_model_is_an_error_that_keeps_the_recording() {
        let (base, _rx) = mock(
            Some((401, r#"{"error":{"message":"bad key"}}"#)),
            Duration::ZERO,
        );
        let p = plan(&base, "");
        let mut local_called = false;
        let run = run_online(
            &p,
            speech(),
            None,
            |t| t.text,
            |_| {
                local_called = true;
                Ok(String::new())
            },
        )
        .await;
        assert!(!local_called);
        assert_eq!(run.record.engine, "online");
        assert_eq!(run.record.error.as_deref(), Some("auth"));
        let err = run.result.unwrap_err();
        let notice = failure_notice(&err);
        assert_eq!(notice.code, NoticeCode::OnlineAsrFailed);
        assert_eq!(notice.detail.as_deref(), Some("Mock: HTTP 401: bad key"));
        // 别的错误照旧是「转写失败」
        let other = failure_notice(&anyhow::anyhow!("model crashed"));
        assert_eq!(other.code, NoticeCode::TranscriptionFailed);
    }

    #[test]
    fn online_text_gets_the_same_cleanup_as_local() {
        let p = plan("http://127.0.0.1:1/v1", "");
        let mut s = app_settings();
        s.chinese_script = crate::settings::ChineseScript::Simplified;
        let t = finish_online(
            Transcript::from("我們用Tauri開發,嗯好的".to_string()),
            &p,
            &s,
        );
        assert_eq!(t.text, "我们用 Tauri 开发，好的");
        assert_eq!(t.language.unwrap().language.as_deref(), Some("zh"));
    }

    #[test]
    fn providers_are_validated_and_ids_generated() {
        let mut s = AsrSettings::default();
        let mut p = provider(" https://api.groq.com/openai/v1/ ");
        p.id = String::new();
        p.timeout_secs = 999;
        let saved = upsert_in(&mut s, p.clone(), Some(" gsk_x ".into())).unwrap();
        assert!(saved.id.starts_with("asr_"));
        assert_eq!(saved.base_url, "https://api.groq.com/openai/v1");
        assert_eq!(saved.timeout_secs, MAX_TIMEOUT_SECS);
        assert_eq!(s.api_key(&saved.id), "gsk_x");
        // 不传密钥时不动已存的
        upsert_in(&mut s, saved.clone(), None).unwrap();
        assert_eq!(s.api_key(&saved.id), "gsk_x");
        for (field, bad, err) in [
            ("url", "ftp://x", "invalid-url"),
            ("url", "not a url", "invalid-url"),
            ("model", " ", "model-required"),
            ("name", "", "name-required"),
        ] {
            let mut q = saved.clone();
            match field {
                "url" => q.base_url = bad.into(),
                "model" => q.model = bad.into(),
                _ => q.name = bad.into(),
            }
            assert_eq!(upsert_in(&mut s, q, None).unwrap_err(), err);
        }
        // 密钥在 Debug 输出里打码
        assert!(!format!("{s:?}").contains("gsk_x"));
    }

    #[test]
    fn online_default_needs_consent_and_deleting_resets_it() {
        let mut s = AsrSettings::default();
        let mut p = provider("http://127.0.0.1:8080/v1");
        p.id = String::new();
        let saved = upsert_in(&mut s, p, None).unwrap();
        let route = format!("online:{}", saved.id);
        assert_eq!(
            set_default_in(&mut s, &route).unwrap_err(),
            "consent-required"
        );
        assert_eq!(s.route(None), Route::Local);
        s.consented_at = Some(1);
        set_default_in(&mut s, &route).unwrap();
        assert_eq!(s.route(None), Route::Online(saved.id.clone()));
        assert_eq!(s.route(Some("local")), Route::Local);
        assert!(set_default_in(&mut s, "online:nope").is_err());
        assert!(set_default_in(&mut s, "cloud").is_err());
        delete_in(&mut s, &saved.id);
        assert_eq!(s.default_route, "local");
        assert_eq!(s.route(Some(&route)), Route::Local);
        assert!(s.api_keys.is_empty());
    }

    #[test]
    fn plans_follow_the_mode_then_the_default() {
        let mut s = AsrSettings::default();
        let mut p = provider("http://127.0.0.1:8080/v1");
        p.id = String::new();
        let saved = upsert_in(&mut s, p, Some("k".into())).unwrap();
        s.consented_at = Some(1);
        let online = format!("online:{}", saved.id);
        assert!(plan_for_route(&s, None, &app_settings()).is_none());
        let plan = plan_for_route(&s, Some(&online), &app_settings()).unwrap();
        assert_eq!(plan.provider.id, saved.id);
        assert_eq!(plan.api_key, "k");
        s.default_route = online;
        assert!(plan_for_route(&s, None, &app_settings()).is_some());
        assert!(plan_for_route(&s, Some("local"), &app_settings()).is_none());
    }

    #[test]
    fn stored_settings_without_new_fields_load() {
        let s: AsrSettings = serde_json::from_value(serde_json::json!({
            "providers": [{ "id": "a", "name": "A", "base_url": "http://x/v1", "model": "m" }]
        }))
        .unwrap();
        assert_eq!(s.default_route, "local");
        let p = &s.providers[0];
        assert_eq!(p.kind, AsrProviderKind::OpenaiCompatible);
        assert_eq!(p.audio_format, AsrAudioFormat::Flac);
        assert!(p.send_custom_words);
        assert_eq!(p.timeout_secs, DEFAULT_TIMEOUT_SECS);
    }

    /// 端到端：用一个真实的 OpenAI 兼容服务识别 manifest 里的录音，走应用自己的线上路径
    /// （`run_online` → 编码、请求、解析 → `finish_online` 的整理和规则层）。默认不跑：
    ///
    /// ```sh
    /// SPEXT_ASR_E2E_URL=http://127.0.0.1:8178/v1 SPEXT_ASR_E2E_MANIFEST=~/.cache/spext-eval/data/ascend/manifest.jsonl \
    ///   SPEXT_ASR_E2E_N=20 SPEXT_ASR_E2E_OUT=/tmp/out.tsv cargo test --lib e2e_online -- --ignored --nocapture
    /// ```
    ///
    /// 可选：`SPEXT_ASR_E2E_FORMAT=wav`、`SPEXT_ASR_E2E_MODEL`、`SPEXT_ASR_E2E_KEY`、`SPEXT_ASR_E2E_PROMPT`、
    /// `SPEXT_ASR_E2E_KIND=gateway`（自建识别翻译服务）。
    /// 输出 TSV：id、参考文本、识别结果、「听写并校正」的结果（只有自建服务有）、请求用时（毫秒）、上传字节数、录音秒数。
    #[tokio::test]
    #[ignore]
    async fn e2e_online() {
        let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
        let (Some(url), Some(manifest)) = (env("SPEXT_ASR_E2E_URL"), env("SPEXT_ASR_E2E_MANIFEST"))
        else {
            panic!("set SPEXT_ASR_E2E_URL and SPEXT_ASR_E2E_MANIFEST");
        };
        let n: usize = env("SPEXT_ASR_E2E_N")
            .and_then(|v| v.parse().ok())
            .unwrap_or(10);
        let mut p = provider(&url);
        p.prompt = env("SPEXT_ASR_E2E_PROMPT").unwrap_or_default();
        p.send_custom_words = false;
        p.timeout_secs = 30;
        if let Some(model) = env("SPEXT_ASR_E2E_MODEL") {
            p.model = model;
        }
        if env("SPEXT_ASR_E2E_KIND").as_deref() == Some("gateway") {
            p.kind = AsrProviderKind::Gateway;
        }
        if env("SPEXT_ASR_E2E_FORMAT").as_deref() == Some("wav") {
            p.audio_format = AsrAudioFormat::Wav;
        }
        let mut s = app_settings();
        s.custom_words.clear();
        s.chinese_script = crate::settings::ChineseScript::Simplified;
        let plan = OnlinePlan::new(p, env("SPEXT_ASR_E2E_KEY").unwrap_or_default(), &s);
        let mut out = String::from("id\tref\thyp\tcorrected\tlatency_ms\tbytes\taudio_secs\n");
        let lines = std::fs::read_to_string(&manifest).unwrap();
        for line in lines.lines().take(n) {
            let item: serde_json::Value = serde_json::from_str(line).unwrap();
            let samples =
                crate::audio_toolkit::read_wav_samples(item["wav"].as_str().unwrap()).unwrap();
            let audio_secs = samples.len() as f32 / 16_000.0;
            let bytes = core::encode(&samples, plan.provider.audio_format.into())
                .0
                .len();
            let started = Instant::now();
            let run = run_online(
                &plan,
                samples,
                None,
                |text| finish_online(text, &plan, &s),
                |_| unreachable!("no local fallback in this test"),
            )
            .await;
            let latency = started.elapsed().as_millis();
            let text = run
                .result
                .map(|t| t.text)
                .unwrap_or_else(|e| format!("ERROR {e}"));
            let corrected = super::super::gateway::correct("", &text);
            let row = format!(
                "{}\t{}\t{}\t{}\t{}\t{}\t{:.2}\n",
                item["id"].as_str().unwrap_or(""),
                item["ref"].as_str().unwrap_or(""),
                text,
                match corrected.spext_correction.and_then(|c| c.reason) {
                    Some(reason) => format!("[{reason}]"),
                    None => corrected.final_text,
                },
                latency,
                bytes,
                audio_secs
            );
            print!("{row}");
            out.push_str(&row);
        }
        if let Some(path) = env("SPEXT_ASR_E2E_OUT") {
            std::fs::write(path, out).unwrap();
        }
    }

    #[test]
    fn every_failure_reason_and_save_error_is_translated() {
        let errors = [
            AsrError::Timeout,
            AsrError::Connect(String::new()),
            AsrError::Http {
                status: 401,
                message: String::new(),
            },
            AsrError::Http {
                status: 404,
                message: String::new(),
            },
            AsrError::Http {
                status: 413,
                message: String::new(),
            },
            AsrError::Http {
                status: 429,
                message: String::new(),
            },
            AsrError::Http {
                status: 500,
                message: String::new(),
            },
            AsrError::Http {
                status: 400,
                message: String::new(),
            },
            AsrError::BadResponse(String::new()),
            AsrError::NotConfigured,
        ];
        for locale in [
            include_str!("../../../src/spext/locales/zh.json"),
            include_str!("../../../src/spext/locales/en.json"),
        ] {
            let json: serde_json::Value = serde_json::from_str(locale).unwrap();
            for e in &errors {
                assert!(
                    json["asr"]["reason"][e.reason()].is_string(),
                    "{}",
                    e.reason()
                );
            }
            for code in [
                "name-required",
                "invalid-url",
                "model-required",
                "consent-required",
            ] {
                assert!(json["asr"]["errors"][code].is_string(), "{code}");
            }
        }
    }

    #[test]
    fn tray_titles_follow_the_tray_language() {
        let zh = crate::tray_i18n::get_tray_translations(Some("zh".into()));
        let en = crate::tray_i18n::get_tray_translations(Some("en".into()));
        assert_eq!(tray_title(NoticeCode::OnlineAsrFailed, &zh), "线上识别失败");
        assert_eq!(
            tray_title(NoticeCode::OnlineAsrFallback, &en),
            "Used Local Recognition"
        );
    }
}
