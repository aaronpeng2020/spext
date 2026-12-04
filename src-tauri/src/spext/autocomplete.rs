//! 打字时的联想补全：续写引擎（M3 工作包 1，设计和实测见 docs/m3.md）。
//!
//! 给一段光标前的文字，返回要不要显示联想、显示什么。工作包 2（macOS 读输入框、灰字悬浮窗、拦截 Tab）
//! 直接调这里的 [`prewarm`]、[`suggest`]、[`cancel`]、[`accepted`]，接口约定见 docs/m3.md「接口说明」。
//!
//! - 纯逻辑（取窗口、检索、提示词、清理、置信度、按词切分）在 `spext_core::autocomplete`；
//! - 续写模型是单独的一个 llama-server 进程（`spext_llm::managed::Managed`），和校正模型的进程互不影响，
//!   经同一个守护启动（应用退出、崩溃不留孤儿）；按需启动、空闲卸载，联想关掉时立刻结束；
//! - 请求走 `spext_llm::completion`：流式、新请求来了取消旧的、够用了提前收手；
//! - 模型下载复用本机内置 LLM 的下载代码（`local_llm::download_model`），放同一个目录。
//!
//! 隐私：打字的内容只用于当次联想，不写历史、不写日志（日志里只有长度、耗时和原因代码）。

use crate::settings::{get_settings, ModelUnloadTimeout};
use log::{debug, info, warn};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use specta::Type;
use spext_core::autocomplete::{
    self as core, clean, prompt, retrieve::Retriever, window, words, HideReason, Piece,
};
use spext_llm::catalog::{self, LlmModel};
use spext_llm::completion::{self, Cancel, Stop};
use spext_llm::managed::{Endpoint, Managed};
use spext_llm::server::ServerOptions;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock, RwLock};
use std::time::{Duration, Instant};
use tauri::AppHandle;

const STORE_KEY: &str = "spext_autocomplete";

/// 窗口：GPU 上最多 600 个字，纯 CPU 200 个字（阶段 0：纯 CPU 时 2B 算 700 token 要 2.4 秒）。
/// 起点按 1/4 窗口成块移动（docs/m3.md「前缀缓存」）。
const WINDOW_GPU: usize = 600;
const WINDOW_CPU: usize = 200;
/// 最多生成几个 token。够用了（一句话写完、或者字数超过显示上限）会提前收手。
const N_PREDICT: u32 = 24;
/// 一次请求最长等多久（冷的长文在纯 CPU 上要一两秒）。
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
/// 空闲卸载的检查间隔；「模型卸载」设成「立即」时联想按 1 分钟算（打字时每隔几秒就要用一次）。
const IDLE_CHECK: Duration = Duration::from_secs(10);
const IMMEDIATE_IDLE_SECS: u64 = 60;
/// 历史检索索引多久看一次有没有新的历史。
const HISTORY_REFRESH: Duration = Duration::from_secs(60);

// ---------------------------------------------------------------------------
// 设置
// ---------------------------------------------------------------------------

/// 联想补全的设置（存在 Handy 设置文件的独立键 `spext_autocomplete` 下）。
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Type)]
#[serde(default)]
pub struct AutocompleteSettings {
    /// 总开关，默认关（读别的应用里的文字很敏感，PLAN 5.9）
    pub enabled: bool,
    /// 续写模型 id；空串是按推荐
    pub model: String,
    /// 置信度门槛（显示部分的平均 token 概率，0～1），低于它不显示
    pub threshold: f32,
    /// 用个人数据（历史、词库）
    pub personal: bool,
    /// 用户自己调过门槛。没调过时门槛跟着模型走（[`default_threshold`]）。
    pub threshold_custom: bool,
    // ---- 工作包 2：接到真实的输入框上（macOS）
    /// 整段接受的键：`tab` / `right_arrow` / `alt_right` / `cmd_right`
    pub accept_key: String,
    /// 按词接受的键：同上，或 `off`
    pub word_key: String,
    /// 停顿多久出联想（毫秒）
    pub pause_ms: u32,
    /// 不工作的应用（bundle id）
    pub blocked_apps: Vec<String>,
    /// 在终端和代码编辑器里也工作（默认不）
    pub dev_apps: bool,
    /// 记录被接受的联想（只记接受的文字，用于个人化；默认记）
    pub record_accepted: bool,
    /// 给 Electron 应用打开辅助功能树（AXManualAccessibility）
    pub electron_ax: bool,
    /// 给 Chrome 系浏览器打开完整的辅助功能树（AXEnhancedUserInterface，可能让浏览器变慢，默认不）
    pub chrome_ax: bool,
}

impl Default for AutocompleteSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            model: String::new(),
            threshold: core::DEFAULT_THRESHOLD,
            personal: true,
            threshold_custom: false,
            accept_key: "tab".into(),
            word_key: "alt_right".into(),
            pause_ms: 200,
            blocked_apps: Vec::new(),
            dev_apps: false,
            record_accepted: true,
            electron_ax: true,
            chrome_ax: false,
        }
    }
}

/// 模型对应的默认门槛：0.8B 把握普遍低一些（docs/m3.md「工作包 2」：0.8B 0.25，2B 0.3）。
pub fn default_threshold(model_id: &str) -> f32 {
    if model_id.contains("0.8b") {
        0.25
    } else {
        core::DEFAULT_THRESHOLD
    }
}

impl AutocompleteSettings {
    /// 实际用的门槛。
    pub fn effective_threshold(&self, model_id: &str) -> f32 {
        if self.threshold_custom {
            self.threshold
        } else {
            default_threshold(model_id)
        }
    }
}

/// 读存下来的设置。工作包 1 存的设置没有 `threshold_custom`：那时的默认门槛是 0.3，存的不是 0.3
/// 就是用户调过的，保留。
fn parse_settings(v: serde_json::Value) -> AutocompleteSettings {
    let had_flag = v.get("threshold_custom").is_some();
    let mut s: AutocompleteSettings = serde_json::from_value(v).unwrap_or_default();
    if !had_flag {
        s.threshold_custom = (s.threshold - core::DEFAULT_THRESHOLD).abs() > 1e-4;
    }
    s
}

fn load_settings(app: &AppHandle) -> AutocompleteSettings {
    super::settings_store(app)
        .ok()
        .and_then(|s| s.get(STORE_KEY))
        .map(parse_settings)
        .unwrap_or_default()
}

// ---------------------------------------------------------------------------
// 对外接口（工作包 2 调用）
// ---------------------------------------------------------------------------

/// 一次联想的输入。
#[derive(Debug, Clone, Default)]
pub struct Request {
    /// 光标前的文字（调用方可以只给最后一两千字）。
    pub before: String,
    /// 光标后的文字（可选）：同一行后面还有字时不显示。
    pub after: Option<String>,
    /// 应用标识（可选，例如 bundle id）。这次只记日志，工作包 2 用来做黑名单。
    pub app: Option<String>,
}

/// 要显示的联想。
#[derive(Debug, Clone, PartialEq)]
pub struct Suggestion {
    /// 灰字（已按前文的习惯补好开头的空格）。
    pub text: String,
    /// 「一次接受一个词」的切分，首尾相接就是 `text`。
    pub words: Vec<String>,
    /// 显示部分的平均 token 概率。
    pub confidence: f32,
}

/// 各阶段耗时（毫秒）。
#[derive(Serialize, Debug, Clone, Copy, Default, PartialEq, Type)]
pub struct Timings {
    /// 从调用到返回。
    pub total_ms: f64,
    /// 取窗口 + 个人化检索 + 拼提示词。
    pub prepare_ms: f64,
    /// 请求（含排队、算前文、生成）。
    pub request_ms: f64,
    /// 请求发出到第一个片段。
    pub first_piece_ms: Option<f64>,
    /// 清理、门槛、分词。
    pub clean_ms: f64,
    /// 这次实际算的前文 token（缓存命中的不算；提前收手时拿不到）。
    pub prompt_tokens: Option<i64>,
    /// 从缓存复用的 token。
    pub cached_tokens: Option<i64>,
    /// 生成了几个片段。
    pub generated: u32,
}

/// 一次联想的结果。
#[derive(Debug, Clone)]
pub struct Answer {
    pub result: Result<Suggestion, HideReason>,
    pub timings: Timings,
    /// 调试和评测用的细节。
    pub detail: Detail,
}

#[derive(Debug, Clone, Default)]
pub struct Detail {
    /// 模型的原始续写。
    pub raw: String,
    /// 清理后的文字（被门槛挡掉时也有）。
    pub cleaned: Option<String>,
    pub confidence: Option<f32>,
    pub history: Vec<String>,
    pub terms: Vec<String>,
    pub prompt_chars: usize,
    pub partial: String,
    pub model: String,
}

/// 用户在打字：后台把当前前文算进缓存，停顿时只剩几个新字要算。不阻塞。
/// 模型没在跑时顺便启动。同一时间只有一个预热请求，新的前文覆盖还没发出去的旧前文。
pub fn prewarm(req: &Request) {
    let Some(e) = engine() else {
        return;
    };
    if !e.settings().enabled || req.before.trim().is_empty() {
        return;
    }
    if !matches!(e.endpoint(), Ok(Some(_))) {
        return;
    }
    let prepared = e.prepare(req);
    e.touch();
    let mut slot = e.prewarm.0.lock().unwrap_or_else(|p| p.into_inner());
    *slot = Some(prepared.prompt);
    e.prewarm.1.notify_one();
}

/// 要不要显示联想、显示什么。阻塞（在工作线程里调）：本机 M5 Max 上热缓存时约几十毫秒。
/// 会取消进行中的旧请求。模型还在加载时不等，返回「不显示（loading）」并在后台继续加载。
pub fn suggest(req: &Request) -> Answer {
    match engine() {
        Some(e) => e.suggest(req, false),
        None => Answer {
            result: Err(HideReason::Disabled),
            timings: Timings::default(),
            detail: Detail::default(),
        },
    }
}

/// 新的击键来了：取消进行中的请求（[`suggest`] 立刻返回 `Cancelled`）。
pub fn cancel() {
    if let Some(e) = engine() {
        e.cancel_current();
    }
}

/// 用户接受了联想（整段或一个词）。PLAN 5.9：打字的上下文不写入历史，只记录被接受的文字——
/// 写进 `spext.db` 的 `autocomplete_accepted` 表（带应用标识和时间，只在本机），进个人化检索和词库统计
/// （见 docs/m3.md「工作包 2」）。设置里「记录接受的联想」关掉时什么都不记。不阻塞。
pub fn accepted(req: &Request, text: &str) {
    debug!(
        "Autocomplete accepted {} char(s) (app: {})",
        text.chars().count(),
        req.app.as_deref().unwrap_or("-")
    );
    let Some(e) = engine() else {
        return;
    };
    if !e.settings().record_accepted || text.trim().is_empty() {
        return;
    }
    let text = text.to_string();
    let app = req.app.clone().unwrap_or_default();
    std::thread::Builder::new()
        .name("spext-autocomplete-accepted".into())
        .spawn(move || match super::lexicon::record_accepted(&text, &app) {
            Ok(()) => {
                if let Some(e) = engine() {
                    e.history_changed();
                }
            }
            Err(err) => warn!("Autocomplete: failed to record an accepted suggestion: {err}"),
        })
        .ok();
}

/// 清空被接受的联想（设置页）。检索索引从头重建。
pub fn clear_accepted() -> Result<u32, String> {
    let n = super::lexicon::clear_accepted()?;
    reindex();
    Ok(n)
}

/// 检索索引从头重建（下次联想时在后台读）。同步（M5）合并进别的设备的历史、被接受的联想（含删除）后也调。
pub fn reindex() {
    if let Some(e) = engine() {
        if let Ok(mut r) = e.history.retriever.write() {
            *r = Retriever::new();
        }
        if let Ok(mut w) = e.history.watermark.lock() {
            *w = (0, None);
        }
        e.history.accepted_mark.store(0, Ordering::SeqCst);
    }
}

/// 当前设置（工作包 2 的 `assist.rs` 用）。
pub fn current_settings() -> Option<AutocompleteSettings> {
    engine().map(|e| e.settings())
}

// ---------------------------------------------------------------------------
// 引擎
// ---------------------------------------------------------------------------

struct Prepared {
    prompt: String,
    /// 窗口里的前文（含没打完的部分），清理时用。
    before: String,
    partial: String,
    grammar: Option<String>,
    /// 放进提示词的个人化内容（清理时判断数字是不是编的）。
    known: String,
    history: Vec<String>,
    terms: Vec<String>,
}

struct HistoryIndex {
    retriever: RwLock<Retriever>,
    /// 已经读到的历史 id、上次检查的时间、是否在读
    watermark: Mutex<(i64, Option<Instant>)>,
    loading: AtomicBool,
    /// 已经读到的被接受的联想（spext.db 的 rowid）
    accepted_mark: AtomicI64,
}

/// 模型装在哪（没下载返回 `None`）。测试里换成临时目录。
type ModelPathFn = Box<dyn Fn(&LlmModel) -> Option<PathBuf> + Send + Sync>;

/// 词库之外的词（Handy 的自定义词）。引擎里不放 `AppHandle`：放了的话测试程序会把 Tauri 的窗口运行时
/// 也链接进来，Windows 上测试程序没有应用清单，一启动就 `STATUS_ENTRYPOINT_NOT_FOUND`。
type ExtraTermsFn = Box<dyn Fn() -> Vec<String> + Send + Sync>;

struct Engine {
    extra_terms: ExtraTermsFn,
    proc: Managed,
    server_exe: Box<dyn Fn() -> Option<PathBuf> + Send + Sync>,
    model_path: ModelPathFn,
    gpu: Box<dyn Fn() -> bool + Send + Sync>,
    log_path: Option<PathBuf>,
    settings: RwLock<AutocompleteSettings>,
    /// 后台启动中
    starting: AtomicBool,
    /// 进行中的正式请求
    current: Mutex<Option<Cancel>>,
    /// 预热：最新的提示词 + 唤醒预热线程
    prewarm: (Mutex<Option<String>>, Condvar),
    last_used: AtomicU64,
    history_db: Option<PathBuf>,
    history: HistoryIndex,
    /// 推荐的模型（第一次用时算）
    recommended: OnceLock<Option<&'static str>>,
}

static ENGINE: OnceLock<Arc<Engine>> = OnceLock::new();

fn engine() -> Option<&'static Arc<Engine>> {
    ENGINE.get()
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or_default()
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

impl Engine {
    fn settings(&self) -> AutocompleteSettings {
        self.settings.read().map(|g| g.clone()).unwrap_or_default()
    }

    fn touch(&self) {
        self.last_used.store(now_ms(), Ordering::Relaxed);
    }

    /// 要用的模型：设置里选的（已下载）> 推荐的（已下载）> 任何一个已下载的。
    fn model(&self) -> Option<(&'static LlmModel, PathBuf)> {
        let chosen = self.settings().model;
        let installed = |m: &'static LlmModel| (self.model_path)(m).map(|p| (m, p));
        if let Some(m) = catalog::find_completion(chosen.trim()) {
            if let Some(x) = installed(m) {
                return Some(x);
            }
        }
        if let Some(Some(id)) = self.recommended.get() {
            if let Some(x) = catalog::find_completion(id).and_then(installed) {
                return Some(x);
            }
        }
        catalog::COMPLETION_MODELS.iter().find_map(installed)
    }

    fn options(&self, model: &LlmModel, path: PathBuf, exe: PathBuf) -> ServerOptions {
        let mut opts = ServerOptions::for_completion(exe, path);
        opts.alias = model.id.to_string();
        opts.gpu = (self.gpu)();
        opts.log_path = self.log_path.clone();
        opts.guard_exe = super::local_llm::guard_exe();
        opts.env_remove = vec!["GGML_METAL_NO_RESIDENCY".into()];
        opts
    }

    /// 在跑的服务；没在跑时在后台启动并返回 `Ok(None)`；没有模型或 llama-server 返回 `Err`。
    fn endpoint(&self) -> Result<Option<Endpoint>, HideReason> {
        let exe = (self.server_exe)().ok_or(HideReason::ModelMissing)?;
        let (model, path) = self.model().ok_or(HideReason::ModelMissing)?;
        match self.proc.try_endpoint() {
            Ok(Some(ep)) if self.proc.model_path().as_deref() == Some(path.as_path()) => {
                return Ok(Some(ep))
            }
            Err(_) => return Ok(None), // 正在启动
            _ => {}
        }
        if !self.starting.swap(true, Ordering::SeqCst) {
            let opts = self.options(model, path, exe);
            let me = engine().cloned();
            std::thread::Builder::new()
                .name("spext-autocomplete-start".into())
                .spawn(move || {
                    if let Some(me) = me {
                        if let Err(e) = me.proc.ensure(opts) {
                            warn!("Autocomplete model failed to start: {e}");
                        }
                        me.starting.store(false, Ordering::SeqCst);
                    }
                })
                .ok();
        }
        Ok(None)
    }

    /// 阻塞地启动（调试命令、评测用）。
    fn endpoint_blocking(&self) -> Result<Endpoint, HideReason> {
        let exe = (self.server_exe)().ok_or(HideReason::ModelMissing)?;
        let (model, path) = self.model().ok_or(HideReason::ModelMissing)?;
        self.proc
            .ensure(self.options(model, path, exe))
            .map_err(|_| HideReason::Error)
    }

    fn window_chars(&self) -> usize {
        if (self.gpu)() {
            WINDOW_GPU
        } else {
            WINDOW_CPU
        }
    }

    fn prepare(&self, req: &Request) -> Prepared {
        let max = self.window_chars();
        let w = window::split(&req.before, max, max / 4);
        let partial_word = w.partial.trim();
        let personal = if self.settings().personal {
            self.refresh_history();
            self.history
                .retriever
                .read()
                .map(|r| r.query(&req.before[w.start..], partial_word))
                .unwrap_or_default()
        } else {
            Default::default()
        };
        let header = prompt::header(&personal);
        Prepared {
            prompt: prompt::build(&header, w.prompt),
            before: req.before[w.start..].to_string(),
            partial: w.partial.to_string(),
            grammar: prompt::partial_grammar(w.partial),
            known: header,
            history: personal.history,
            terms: personal.terms,
        }
    }

    fn cancel_current(&self) {
        if let Some(c) = self
            .current
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .take()
        {
            c.cancel();
        }
    }

    /// `debug`：设置页的「试一试」和评测：不看总开关，模型没在跑时等它启动。
    fn suggest(&self, req: &Request, debug: bool) -> Answer {
        let t0 = Instant::now();
        let mut timings = Timings::default();
        let mut detail = Detail::default();
        let done = |result, mut timings: Timings, detail| {
            timings.total_ms = ms(t0.elapsed());
            Answer {
                result,
                timings,
                detail,
            }
        };
        let settings = self.settings();
        if !settings.enabled && !debug {
            return done(Err(HideReason::Disabled), timings, detail);
        }
        if req.before.trim().is_empty() {
            return done(Err(HideReason::EmptyContext), timings, detail);
        }
        if let Some(after) = &req.after {
            let line = after.split('\n').next().unwrap_or("");
            if line.chars().any(|c| !c.is_whitespace() && !is_closing(c)) {
                return done(Err(HideReason::CursorMidLine), timings, detail);
            }
        }
        // 新的请求：先取消旧的，丢掉还没发出去的预热
        let cancel = Cancel::new();
        {
            let mut cur = self.current.lock().unwrap_or_else(|p| p.into_inner());
            if let Some(old) = cur.replace(cancel.clone()) {
                old.cancel();
            }
        }
        if let Ok(mut p) = self.prewarm.0.lock() {
            *p = None;
        }
        self.touch();
        let ep = if debug {
            self.endpoint_blocking()
        } else {
            self.endpoint().and_then(|e| e.ok_or(HideReason::Loading))
        };
        let ep = match ep {
            Ok(ep) => ep,
            Err(r) => return done(Err(r), timings, detail),
        };
        detail.model = self
            .model()
            .map(|(m, _)| m.id.to_string())
            .unwrap_or_default();
        let threshold = settings.effective_threshold(&detail.model);

        let t = Instant::now();
        let p = self.prepare(req);
        timings.prepare_ms = ms(t.elapsed());
        detail.history = p.history.clone();
        detail.terms = p.terms.clone();
        detail.prompt_chars = p.prompt.chars().count();
        detail.partial = p.partial.clone();

        let t = Instant::now();
        let creq = completion::Request {
            prompt: &p.prompt,
            n_predict: N_PREDICT,
            grammar: p.grammar.as_deref(),
        };
        let partial_len = p.partial.len();
        let out = completion::complete(
            ep.port,
            &ep.api_key,
            &creq,
            REQUEST_TIMEOUT,
            &cancel,
            |text| !enough(text.get(partial_len..).unwrap_or("")),
        );
        {
            let mut cur = self.current.lock().unwrap_or_else(|p| p.into_inner());
            if cur.as_ref().is_some_and(|c| c.same(&cancel)) {
                *cur = None;
            }
        }
        timings.request_ms = ms(t.elapsed());
        self.touch();
        let out = match out {
            Ok(o) => o,
            Err(completion::Error::Cancelled) => {
                return done(Err(HideReason::Cancelled), timings, detail)
            }
            Err(e) => {
                warn!("Autocomplete request failed: {e}");
                return done(Err(HideReason::Error), timings, detail);
            }
        };
        timings.first_piece_ms = out.first_piece_ms;
        timings.prompt_tokens = out.timings.map(|t| t.prompt_n);
        timings.cached_tokens = out.timings.map(|t| t.cache_n);
        timings.generated = out.pieces.len() as u32;

        let t = Instant::now();
        let raw = out.text();
        detail.raw = raw.clone();
        let cleaned = clean::clean(&clean::Input {
            before: &p.before,
            raw: &raw,
            partial: &p.partial,
            known: &p.known,
            complete: out.stop != Some(Stop::Limit),
        });
        let result = cleaned.and_then(|c| {
            let pieces: Vec<Piece> = out
                .pieces
                .iter()
                .map(|(text, logprob)| Piece {
                    text: text.clone(),
                    logprob: *logprob,
                })
                .collect();
            // 用户打了一半的单词是语法硬加的，那几个 token 的概率不算（模型本来不一定想写它）
            let range = after_partial(&pieces, c.range.clone(), partial_len);
            let conf = core::confidence(&pieces, range).unwrap_or(0.0);
            detail.cleaned = Some(c.text.clone());
            detail.confidence = Some(conf);
            if conf < threshold {
                return Err(HideReason::LowConfidence);
            }
            let words = words::split_words(&c.text, &p.terms);
            Ok(Suggestion {
                text: c.text,
                words,
                confidence: conf,
            })
        });
        timings.clean_ms = ms(t.elapsed());
        debug!(
            "Autocomplete: {} in {:.0} ms (prompt {:?} tok, cached {:?})",
            match &result {
                Ok(_) => "show",
                Err(r) => r.code(),
            },
            ms(t0.elapsed()),
            timings.prompt_tokens,
            timings.cached_tokens
        );
        done(result, timings, detail)
    }

    // ---- 历史检索

    /// 第一次用时在后台读全部历史建索引；之后每 [`HISTORY_REFRESH`] 看一次有没有新的。不阻塞。
    fn refresh_history(&self) {
        let Some(db) = self.history_db.clone() else {
            return;
        };
        {
            let mut wm = self
                .history
                .watermark
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            if wm.1.is_some_and(|t| t.elapsed() < HISTORY_REFRESH) {
                return;
            }
            wm.1 = Some(Instant::now());
        }
        if self.history.loading.swap(true, Ordering::SeqCst) {
            return;
        }
        let me = engine().cloned();
        std::thread::Builder::new()
            .name("spext-autocomplete-history".into())
            .spawn(move || {
                let Some(me) = me else {
                    return;
                };
                let t = Instant::now();
                let after = me.history.watermark.lock().map(|w| w.0).unwrap_or(0);
                match read_history(&db, after) {
                    Ok(rows) => {
                        let terms = lexicon_terms((me.extra_terms)());
                        if let Ok(mut r) = me.history.retriever.write() {
                            // 先设词库：句子里的词库词整个算一个特征
                            r.set_terms(terms);
                            for (_, text) in &rows {
                                r.add_entry(text);
                            }
                            if let (Some(last), Ok(mut wm)) =
                                (rows.last(), me.history.watermark.lock())
                            {
                                wm.0 = last.0;
                            }
                            if !rows.is_empty() {
                                info!(
                                    "Autocomplete: indexed {} history entries ({} sentences) in {:?}",
                                    rows.len(),
                                    r.len(),
                                    t.elapsed()
                                );
                            }
                        }
                    }
                    Err(e) => warn!("Autocomplete: failed to read history: {e}"),
                }
                // 被接受的联想（spext.db，工作包 2）也进检索
                let after = me.history.accepted_mark.load(Ordering::SeqCst);
                if let Ok(rows) = super::lexicon::accepted_since(after) {
                    if let (Some(last), Ok(mut r)) = (rows.last(), me.history.retriever.write()) {
                        for (_, text) in &rows {
                            r.add_entry(text);
                        }
                        me.history.accepted_mark.store(last.0, Ordering::SeqCst);
                    }
                }
                me.history.loading.store(false, Ordering::SeqCst);
            })
            .ok();
    }

    /// 有新的被接受的联想：下次联想时就去读，不等一分钟。
    fn history_changed(&self) {
        if let Ok(mut w) = self.history.watermark.lock() {
            w.1 = None;
        }
    }

    fn idle_tick(&self, app: &AppHandle) {
        if !matches!(self.proc.try_endpoint(), Ok(Some(_))) {
            return;
        }
        // 联想关着时进程只可能是「试一试」拉起来的：1 分钟没用就关
        let limit = if !self.settings().enabled {
            IMMEDIATE_IDLE_SECS
        } else {
            match get_settings(app).model_unload_timeout {
                ModelUnloadTimeout::Never => return,
                ModelUnloadTimeout::Immediately => IMMEDIATE_IDLE_SECS,
                other => other.to_seconds().unwrap_or(u64::MAX / 1000),
            }
        };
        let idle = now_ms().saturating_sub(self.last_used.load(Ordering::Relaxed));
        if idle > limit * 1000 {
            self.proc.stop(&format!("idle for {}s", idle / 1000));
        }
    }

    /// 预热线程：取最新的提示词发一个只生成 1 个 token 的请求，把前文算进缓存。
    fn prewarm_loop(&self) {
        loop {
            let prompt = {
                let mut slot = self.prewarm.0.lock().unwrap_or_else(|p| p.into_inner());
                while slot.is_none() {
                    slot = self.prewarm.1.wait(slot).unwrap_or_else(|p| p.into_inner());
                }
                slot.take()
            };
            let (Some(prompt), Ok(Some(ep))) = (prompt, self.proc.try_endpoint()) else {
                continue;
            };
            let req = completion::Request {
                prompt: &prompt,
                n_predict: 1,
                grammar: None,
            };
            if let Err(e) = completion::complete(
                ep.port,
                &ep.api_key,
                &req,
                REQUEST_TIMEOUT,
                &Cancel::new(),
                |_| true,
            ) {
                debug!("Autocomplete prewarm failed: {e}");
            }
        }
    }
}

fn is_closing(c: char) -> bool {
    matches!(
        c,
        ')' | '）' | ']' | '】' | '}' | '"' | '”' | '\'' | '’' | '」' | '』' | '》'
    )
}

/// 生成够用了：有一句话写完了，或者字数超过显示上限（多要一个字，截断时才知道最后一个词完没完）。
fn enough(text: &str) -> bool {
    text.contains(['。', '！', '？', '!', '?', '\n']) || core::units(text) > core::MAX_UNITS + 1
}

/// 置信度从「用户打了一半的单词」之后的第一个片段算起；之后没有片段了就还用原来的范围。
fn after_partial(
    pieces: &[Piece],
    range: std::ops::Range<usize>,
    partial_len: usize,
) -> std::ops::Range<usize> {
    if partial_len == 0 {
        return range;
    }
    let mut off = 0;
    for p in pieces {
        if off >= partial_len {
            break;
        }
        off += p.text.len();
    }
    if off < range.end {
        off.max(range.start)..range.end
    } else {
        range
    }
}

/// Handy 历史表里 id 大于 `after` 的记录，每条用用户最终拿到的文本（改后 > 校正后 > 识别原文）。
fn read_history(db: &std::path::Path, after: i64) -> rusqlite::Result<Vec<(i64, String)>> {
    if !db.exists() {
        return Ok(Vec::new());
    }
    let conn = Connection::open_with_flags(db, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    conn.busy_timeout(Duration::from_secs(2))?;
    let has_edits: bool = conn
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'spext_entry_edits'",
            [],
            |r| r.get::<_, i64>(0),
        )
        .map(|n| n > 0)?;
    let sql = if has_edits {
        "SELECT h.id, COALESCE(NULLIF(e.edited_text, ''), NULLIF(h.post_processed_text, ''), h.transcription_text)
         FROM transcription_history h
         LEFT JOIN spext_entry_edits e ON e.file_name = h.file_name AND e.deleted = 0
         WHERE h.id > ?1 ORDER BY h.id"
    } else {
        "SELECT id, COALESCE(NULLIF(post_processed_text, ''), transcription_text)
         FROM transcription_history WHERE id > ?1 ORDER BY id"
    };
    let mut stmt = conn.prepare(sql)?;
    let rows = stmt.query_map(params![after], |r| {
        Ok((
            r.get(0)?,
            r.get::<_, Option<String>>(1)?.unwrap_or_default(),
        ))
    })?;
    rows.collect()
}

/// 词库里的词 + Handy 的自定义词。
fn lexicon_terms(extra: Vec<String>) -> Vec<String> {
    let mut out: Vec<String> = super::lexicon::with_store(|s| s.list_terms())
        .map(|rows| rows.into_iter().map(|r| r.term).collect())
        .unwrap_or_default();
    for w in extra {
        let w = w.trim().to_string();
        if !w.is_empty() && !out.contains(&w) {
            out.push(w);
        }
    }
    out
}

fn new_engine(
    extra_terms: ExtraTermsFn,
    server_exe: Box<dyn Fn() -> Option<PathBuf> + Send + Sync>,
    model_path: ModelPathFn,
    gpu: Box<dyn Fn() -> bool + Send + Sync>,
    log_path: Option<PathBuf>,
    settings: AutocompleteSettings,
    history_db: Option<PathBuf>,
) -> Arc<Engine> {
    Arc::new(Engine {
        extra_terms,
        proc: Managed::new(),
        server_exe,
        model_path,
        gpu,
        log_path,
        settings: RwLock::new(settings),
        starting: AtomicBool::new(false),
        current: Mutex::new(None),
        prewarm: (Mutex::new(None), Condvar::new()),
        last_used: AtomicU64::new(now_ms()),
        history_db,
        history: HistoryIndex {
            retriever: RwLock::new(Retriever::new()),
            watermark: Mutex::new((0, None)),
            loading: AtomicBool::new(false),
            accepted_mark: AtomicI64::new(0),
        },
        recommended: OnceLock::new(),
    })
}

fn spawn_prewarm_thread(e: Arc<Engine>) {
    std::thread::Builder::new()
        .name("spext-autocomplete-prewarm".into())
        .spawn(move || e.prewarm_loop())
        .ok();
}

/// 应用启动时调用（`initialize_core_logic`，在 `local_llm::init` 之后）。联想关着时什么都不启动。
pub fn init(app: &AppHandle) {
    let data_dir = crate::portable::app_data_dir(app).ok();
    let log_path = super::local_llm::log_dir().map(|d| d.join("spext-autocomplete-server.log"));
    let terms_app = app.clone();
    let e = new_engine(
        Box::new(move || get_settings(&terms_app).custom_words),
        Box::new(super::local_llm::server_exe),
        Box::new(super::local_llm::installed_path),
        Box::new(super::local_llm::gpu_wanted),
        log_path,
        load_settings(app),
        data_dir.map(|d| d.join("history.db")),
    );
    if ENGINE.set(e.clone()).is_err() {
        return;
    }
    spawn_prewarm_thread(e.clone());
    // 工作包 2：接到真实的输入框上（总开关开着才启动）
    super::assist::init(app);
    let app = app.clone();
    std::thread::Builder::new()
        .name("spext-autocomplete-idle".into())
        .spawn(move || {
            // 推荐要查 GPU（可能起一次识别引擎的工作进程），放后台
            let _ = e.recommended.get_or_init(|| recommendation(&app).model_id);
            loop {
                std::thread::sleep(IDLE_CHECK);
                e.idle_tick(&app);
            }
        })
        .ok();
}

fn recommendation(app: &AppHandle) -> catalog::CompletionRecommendation {
    catalog::recommend_completion(
        spext_llm::system::total_memory_bytes().unwrap_or(0) / (1024 * 1024),
        super::local_llm::has_gpu_accel(app),
        super::local_llm::other_models_memory_mb(app),
    )
}

// ---------------------------------------------------------------------------
// 命令（设置页、调试）
// ---------------------------------------------------------------------------

#[derive(Serialize, Debug, Clone, Type)]
pub struct AutocompleteModel {
    pub id: String,
    pub name: String,
    pub size_bytes: u64,
    pub memory_mb: u64,
    pub license: String,
    pub repo: String,
    pub downloaded: bool,
}

#[derive(Serialize, Debug, Clone, Type)]
pub struct AutocompleteStatus {
    /// 这个构建带了 llama-server。
    pub available: bool,
    pub models: Vec<AutocompleteModel>,
    pub recommended: Option<String>,
    /// `gpu_and_memory` / `no_gpu` / `memory` / `not_enough_memory`
    pub reason: String,
    /// 实际会用的模型（设置里选的或推荐的，已下载）。
    pub active_model: Option<String>,
    pub running: bool,
    /// 个人化检索索引里的历史句子数。
    pub history_sentences: u32,
    pub settings: AutocompleteSettings,
    /// 实际会用的模型的默认门槛（用户没调过门槛时用它）。
    pub default_threshold: f32,
}

#[tauri::command]
#[specta::specta]
pub async fn get_autocomplete_status(app: AppHandle) -> Result<AutocompleteStatus, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let e = engine().ok_or("not initialized")?;
        let rec = recommendation(&app);
        let _ = e.recommended.set(rec.model_id);
        Ok(AutocompleteStatus {
            available: (e.server_exe)().is_some(),
            models: catalog::COMPLETION_MODELS
                .iter()
                .map(|m| AutocompleteModel {
                    id: m.id.into(),
                    name: m.name.into(),
                    size_bytes: m.size_bytes,
                    memory_mb: m.memory_mb,
                    license: m.license.into(),
                    repo: m.repo.into(),
                    downloaded: (e.model_path)(m).is_some(),
                })
                .collect(),
            recommended: rec.model_id.map(str::to_string),
            reason: serde_json::to_value(rec.reason)
                .ok()
                .and_then(|v| v.as_str().map(str::to_string))
                .unwrap_or_default(),
            active_model: e.model().map(|(m, _)| m.id.to_string()),
            running: e.proc.running(),
            history_sentences: e
                .history
                .retriever
                .read()
                .map(|r| r.len() as u32)
                .unwrap_or(0),
            settings: e.settings(),
            default_threshold: default_threshold(
                &e.model().map(|(m, _)| m.id.to_string()).unwrap_or_default(),
            ),
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
#[specta::specta]
pub fn set_autocomplete_settings(
    app: AppHandle,
    settings: AutocompleteSettings,
) -> Result<(), String> {
    let mut settings = settings;
    settings.threshold = settings.threshold.clamp(0.0, 1.0);
    super::assist::sanitize(&mut settings);
    let store = super::settings_store(&app)?;
    store.set(
        STORE_KEY,
        serde_json::to_value(&settings).map_err(|e| e.to_string())?,
    );
    let e = engine().ok_or("not initialized")?;
    let old = e.settings();
    if let Ok(mut g) = e.settings.write() {
        *g = settings.clone();
    }
    super::assist::apply(&settings);
    if !settings.enabled || settings.model != old.model {
        e.cancel_current();
        e.proc.stop(if settings.enabled {
            "autocomplete model changed"
        } else {
            "autocomplete turned off"
        });
    }
    Ok(())
}

/// 下载续写模型（事件同本机内置 LLM 的下载）。下载完如果还没选模型就选它。
#[tauri::command]
#[specta::specta]
pub async fn download_autocomplete_model(app: AppHandle, model_id: String) -> Result<(), String> {
    let model = catalog::find_completion(&model_id).ok_or("unknown model")?;
    if super::local_llm::download_model(&app, model).await? {
        let e = engine().ok_or("not initialized")?;
        let mut s = e.settings();
        if catalog::find_completion(&s.model)
            .and_then(|m| (e.model_path)(m))
            .is_none()
        {
            s.model = model.id.to_string();
            set_autocomplete_settings(app, s)?;
        }
    }
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn cancel_autocomplete_download(model_id: String) {
    super::local_llm::cancel_download(&model_id);
}

#[tauri::command]
#[specta::specta]
pub fn delete_autocomplete_model(model_id: String) -> Result<(), String> {
    let model = catalog::find_completion(&model_id).ok_or("unknown model")?;
    if let Some(e) = engine() {
        if let Some(p) = (e.model_path)(model) {
            if e.proc.model_path() == Some(p) {
                e.cancel_current();
                e.proc.stop("model deleted");
            }
        }
    }
    super::local_llm::delete_model_files(model)
}

/// 调试命令的结果：联想（或不显示的原因）、把握、各阶段耗时和中间结果。
#[derive(Serialize, Debug, Clone, Type)]
pub struct AutocompleteDebug {
    pub shown: bool,
    pub text: Option<String>,
    pub words: Vec<String>,
    /// 不显示的原因代码（`low_confidence`、`repeat`……）
    pub reason: Option<String>,
    pub confidence: Option<f32>,
    pub raw: String,
    pub cleaned: Option<String>,
    pub history: Vec<String>,
    pub terms: Vec<String>,
    pub prompt_chars: u32,
    pub model: String,
    pub timings: Timings,
}

impl From<Answer> for AutocompleteDebug {
    fn from(a: Answer) -> Self {
        let (shown, text, words, reason) = match a.result {
            Ok(s) => (true, Some(s.text), s.words, None),
            Err(r) => (false, None, Vec::new(), Some(r.code().to_string())),
        };
        Self {
            shown,
            text,
            words,
            reason,
            confidence: a.detail.confidence,
            raw: a.detail.raw,
            cleaned: a.detail.cleaned,
            history: a.detail.history,
            terms: a.detail.terms,
            prompt_chars: a.detail.prompt_chars as u32,
            model: a.detail.model,
            timings: a.timings,
        }
    }
}

/// 设置页的「试一试」：和 [`suggest`] 走同一条路径，但模型没在跑时等它启动（第一次要一两秒）。
/// 联想的总开关关着也能试（只是不会出现在别的应用里）。
#[tauri::command]
#[specta::specta]
pub async fn autocomplete_debug(
    before: String,
    after: Option<String>,
) -> Result<AutocompleteDebug, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let e = engine().ok_or("not initialized")?;
        let req = Request {
            before,
            after,
            app: None,
        };
        Ok(e.suggest(&req, true).into())
    })
    .await
    .map_err(|e| e.to_string())?
}

// ---------------------------------------------------------------------------
// 测试和评测
// ---------------------------------------------------------------------------

#[cfg(test)]
impl Engine {
    /// 同步地预热（评测要确定的顺序；应用里是预热线程异步发）。
    fn prewarm_now(&self, req: &Request) {
        let p = self.prepare(req);
        if let Ok(ep) = self.endpoint_blocking() {
            let r = completion::Request {
                prompt: &p.prompt,
                n_predict: 1,
                grammar: None,
            };
            let _ = completion::complete(
                ep.port,
                &ep.api_key,
                &r,
                REQUEST_TIMEOUT,
                &Cancel::new(),
                |_| true,
            );
        }
    }

    /// 只算前文、生成 1 个 token，返回服务端报的重算 / 复用 token 和耗时（量缓存用）。
    fn probe_now(&self, req: &Request) -> Option<completion::Timings> {
        let p = self.prepare(req);
        let ep = self.endpoint_blocking().ok()?;
        let r = completion::Request {
            prompt: &p.prompt,
            n_predict: 1,
            grammar: None,
        };
        completion::complete(
            ep.port,
            &ep.api_key,
            &r,
            REQUEST_TIMEOUT,
            &Cancel::new(),
            |_| true,
        )
        .ok()?
        .timings
    }

    fn set_settings_for_test(&self, s: AutocompleteSettings) {
        if let Ok(mut g) = self.settings.write() {
            *g = s;
        }
    }

    fn set_retriever_for_test(&self, r: Retriever) {
        if let Ok(mut g) = self.history.retriever.write() {
            *g = r;
        }
        // 不去读 history.db
        if let Ok(mut w) = self.history.watermark.lock() {
            w.1 = Some(Instant::now() + Duration::from_secs(3600));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thresholds_follow_the_model_unless_customized() {
        assert_eq!(default_threshold("qwen3.5-0.8b-base"), 0.25);
        assert_eq!(default_threshold("qwen3.5-2b-base"), 0.3);
        assert_eq!(default_threshold(""), core::DEFAULT_THRESHOLD);
        let s = AutocompleteSettings::default();
        assert_eq!(s.effective_threshold("qwen3.5-0.8b-base"), 0.25);
        // 工作包 1 存的设置：门槛还是当时的默认 0.3 → 没调过，跟着模型走
        let old = parse_settings(serde_json::json!({"enabled": true, "threshold": 0.3}));
        assert!(!old.threshold_custom);
        assert_eq!(old.effective_threshold("qwen3.5-0.8b-base"), 0.25);
        assert!(old.record_accepted && old.electron_ax && !old.chrome_ax && !old.dev_apps);
        assert_eq!(old.accept_key, "tab");
        // 调过的（不是 0.3）：保留
        let custom = parse_settings(serde_json::json!({"threshold": 0.42}));
        assert!(custom.threshold_custom);
        assert_eq!(custom.effective_threshold("qwen3.5-0.8b-base"), 0.42);
        // 新版存的：以标记为准
        let new = parse_settings(serde_json::json!({"threshold": 0.42, "threshold_custom": false}));
        assert_eq!(new.effective_threshold("qwen3.5-2b-base"), 0.3);
    }

    fn test_engine(models: PathBuf, server: Option<PathBuf>, gpu: bool) -> Arc<Engine> {
        new_engine(
            Box::new(Vec::new),
            Box::new(move || server.clone().filter(|p| p.is_file())),
            Box::new(move |m: &LlmModel| Some(models.join(m.filename)).filter(|p| p.is_file())),
            Box::new(move || gpu),
            Some(std::env::temp_dir().join("spext-autocomplete-eval-server.log")),
            AutocompleteSettings {
                enabled: true,
                ..Default::default()
            },
            None,
        )
    }

    #[test]
    fn settings_default_off() {
        let s = AutocompleteSettings::default();
        assert!(!s.enabled);
        assert!(s.personal);
        assert_eq!(s.threshold, core::DEFAULT_THRESHOLD);
        // 老的设置文件少字段时用默认值
        let s: AutocompleteSettings = serde_json::from_str(r#"{"enabled":true}"#).unwrap();
        assert!(s.enabled && s.personal);
    }

    #[test]
    fn early_stop_rules() {
        assert!(enough("审阅，如有问题，请指正。"));
        assert!(!enough("审阅，如有问题，"));
        assert!(enough(&"字".repeat(core::MAX_UNITS + 2)));
        assert!(!enough(&"字".repeat(core::MAX_UNITS + 1)));
    }

    #[test]
    fn confidence_skips_the_forced_partial_word() {
        let p = |t: &str, lp: f32| Piece {
            text: t.into(),
            logprob: Some(lp),
        };
        // 「 cursor」是语法硬加的（-13），后面的「 写」才算
        let pieces = [p(" cursor", -13.0), p(" 写", -0.2)];
        let r = after_partial(&pieces, 4..11, 4);
        assert_eq!(r, 7..11);
        // 后面没有片段了：还用原来的范围
        assert_eq!(after_partial(&pieces[..1], 4..7, 4), 4..7);
        assert_eq!(after_partial(&pieces, 0..11, 0), 0..11);
    }

    #[test]
    fn no_model_means_model_missing_and_disabled_means_disabled() {
        let dir = tempfile::tempdir().unwrap();
        let e = test_engine(dir.path().into(), None, false);
        let req = Request {
            before: "你好".into(),
            ..Default::default()
        };
        assert_eq!(e.suggest(&req, false).result, Err(HideReason::ModelMissing));
        let empty = Request::default();
        assert_eq!(
            e.suggest(&empty, false).result,
            Err(HideReason::EmptyContext)
        );
        let mid = Request {
            before: "你好".into(),
            after: Some("世界\n".into()),
            app: None,
        };
        assert_eq!(
            e.suggest(&mid, false).result,
            Err(HideReason::CursorMidLine)
        );
        let end = Request {
            before: "你好".into(),
            after: Some("）\n下一行".into()),
            app: None,
        };
        assert_eq!(e.suggest(&end, false).result, Err(HideReason::ModelMissing));
        e.set_settings_for_test(AutocompleteSettings::default());
        assert_eq!(e.suggest(&req, false).result, Err(HideReason::Disabled));
    }

    #[test]
    fn history_is_read_with_the_final_text() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("history.db");
        let conn = Connection::open(&db).unwrap();
        conn.execute_batch(
            "CREATE TABLE transcription_history (id INTEGER PRIMARY KEY, file_name TEXT,
                transcription_text TEXT, post_processed_text TEXT);
             INSERT INTO transcription_history VALUES (1, 'a.wav', '原文一', NULL);
             INSERT INTO transcription_history VALUES (2, 'b.wav', '原文二', '校正二');",
        )
        .unwrap();
        let rows = read_history(&db, 0).unwrap();
        assert_eq!(rows, vec![(1, "原文一".into()), (2, "校正二".into())]);
        conn.execute_batch(&format!(
            "{}; INSERT INTO spext_entry_edits VALUES ('b.wav', 'x', '改后二', 'history', 0, 0, 0);",
            super::super::entries::EDITS_SQL
        ))
        .unwrap();
        let rows = read_history(&db, 1).unwrap();
        assert_eq!(rows, vec![(2, "改后二".into())]);
        assert!(read_history(&dir.path().join("none.db"), 0)
            .unwrap()
            .is_empty());
    }

    /// 评测（docs/m3.md）：联想走引擎的完整路径（取窗口 → 个人化检索 → 提示词 → llama-server → 清理 → 门槛）。
    /// 由 `eval/autocomplete/run.py --backend app` 调用，默认忽略。环境变量：
    ///
    /// - `SPEXT_LLAMA_SERVER`；`SPEXT_AC_MODELS_DIR`：放 GGUF 的目录；`SPEXT_AC_MODEL`：模型 id；
    ///   `SPEXT_AC_GPU=0` 纯 CPU；`SPEXT_AC_THRESHOLD`：门槛（默认 0.3）
    /// - `SPEXT_AC_CASES`：JSON，`{prompts, personal_prompts, personal_context, long_context, distractors}`
    /// - `SPEXT_AC_OUT`：结果 jsonl
    #[test]
    #[ignore]
    fn e2e_autocomplete_eval() {
        use std::io::Write;
        let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
        let server = PathBuf::from(env("SPEXT_LLAMA_SERVER").expect("SPEXT_LLAMA_SERVER"));
        let models = PathBuf::from(env("SPEXT_AC_MODELS_DIR").expect("SPEXT_AC_MODELS_DIR"));
        let model = env("SPEXT_AC_MODEL").unwrap_or_else(|| "qwen3.5-2b-base".into());
        let gpu = env("SPEXT_AC_GPU").as_deref() != Some("0");
        let threshold: f32 = env("SPEXT_AC_THRESHOLD")
            .and_then(|v| v.parse().ok())
            .unwrap_or(core::DEFAULT_THRESHOLD);
        let cases: serde_json::Value = serde_json::from_str(
            &std::fs::read_to_string(env("SPEXT_AC_CASES").expect("SPEXT_AC_CASES")).unwrap(),
        )
        .unwrap();
        let mut out = std::fs::File::create(env("SPEXT_AC_OUT").expect("SPEXT_AC_OUT")).unwrap();

        let e = test_engine(models, Some(server), gpu);
        let settings = |personal: bool| AutocompleteSettings {
            enabled: true,
            model: model.clone(),
            threshold,
            // 评测给的门槛原样用
            threshold_custom: true,
            personal,
            ..Default::default()
        };
        e.set_settings_for_test(settings(false));
        // 个人数据：阶段 0 的虚构词库和历史
        let mut r = Retriever::new();
        let pc = &cases["personal_context"];
        r.set_terms(
            pc["vocabulary"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_str().unwrap().to_string())
                .collect(),
        );
        for h in pc["history"].as_array().unwrap() {
            r.add_entry(h.as_str().unwrap());
        }
        e.set_retriever_for_test(r);

        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let mut write = |id: &str, mode: &str, before: &str, a: &Answer| {
                let d: AutocompleteDebug = a.clone().into();
                let mut v = serde_json::to_value(&d).unwrap();
                v["id"] = id.into();
                v["mode"] = mode.into();
                v["before"] = before.into();
                writeln!(out, "{v}").unwrap();
            };
            let ask = |before: &str| {
                e.suggest(
                    &Request {
                        before: before.into(),
                        ..Default::default()
                    },
                    true,
                )
            };
            let cut4 = |s: &str| -> String {
                let n = s.chars().count();
                s.chars().take(n.saturating_sub(4)).collect()
            };
            // 冷启动：服务没在跑，第一次请求含启动 llama-server、加载模型
            for i in 0..3 {
                e.proc.stop("eval");
                let a = ask("附件是本月的工作总结，请您");
                write(&format!("__coldstart{i}__"), "coldstart", "", &a);
            }
            let prompts: Vec<(String, String)> = cases["prompts"]
                .as_array()
                .unwrap()
                .iter()
                .map(|p| {
                    (
                        p["id"].as_str().unwrap().to_string(),
                        p["prefix"].as_str().unwrap().to_string(),
                    )
                })
                .collect();
            let personal: Vec<(String, String)> = cases["personal_prompts"]
                .as_array()
                .unwrap()
                .iter()
                .map(|p| {
                    (
                        p["id"].as_str().unwrap().to_string(),
                        p["prefix"].as_str().unwrap().to_string(),
                    )
                })
                .collect();
            let long = cases["long_context"].as_str().unwrap_or("").to_string();

            // 热缓存：先预热「前文去掉最后 4 个字」（模拟打字时的增量预热），再请求完整前文
            let warm = |id: &str,
                        mode: &str,
                        before: &str,
                        write: &mut dyn FnMut(&str, &str, &str, &Answer)| {
                e.prewarm_now(&Request {
                    before: cut4(before),
                    ..Default::default()
                });
                let a = ask(before);
                write(id, mode, before, &a);
            };
            for (id, p) in &prompts {
                warm(id, "warm", p, &mut write);
            }
            // 冷：新输入框（缓存里是上一条前文）
            for (id, p) in &prompts {
                let a = ask(p);
                write(id, "cold", p, &a);
            }
            // 长文：在约 1000 字的文档后面（窗口截到最后 600 字）
            for (id, p) in &prompts {
                let before = format!("{long}{p}");
                let a = ask(&before);
                write(id, "long", p, &a);
                warm(id, "longwarm", &before, &mut write);
            }
            // 个人化：10 条个人化前文的命中，40 条普通前文的串台
            e.set_settings_for_test(settings(true));
            for (id, p) in personal.iter().chain(prompts.iter()) {
                warm(id, "personal", p, &mut write);
            }
            // 同上，但个人历史里混进约 200 句真实的口语句子（校正评测的用例），看检索会不会捞出不相关的句子
            if let Some(extra) = cases["distractors"].as_array() {
                if let Ok(mut r) = e.history.retriever.write() {
                    for h in extra {
                        r.add_entry(h.as_str().unwrap_or(""));
                    }
                }
                for (id, p) in personal.iter().chain(prompts.iter()) {
                    warm(id, "personal_big", p, &mut write);
                }
            }
            e.set_settings_for_test(settings(false));

            // 缓存：长文里打字（逐字预热），然后退格、中间插字、换输入框，看各重算多少。
            // 每种情形都重启服务、重新打一遍字，从「刚打完字」的状态做这一种改动（互不影响）；
            // 只算前文（生成 1 个 token），拿服务端报的重算 / 复用 token 数（正式请求提前收手时拿不到）
            // 400 字 + 打 150 字 = 550 字，不越过 600 字的窗口（越过时窗口起点后移，整段重算一次，
            // 见 `window_shift`）
            let typed: String = long.chars().skip(400).take(150).collect();
            let head: String = long.chars().take(400).collect();
            let cur = format!("{head}{typed}");
            let n = cur.chars().count();
            let take = |k: usize| cur.chars().take(k).collect::<String>();
            let skip = |k: usize| cur.chars().skip(k).collect::<String>();
            let other = "周末要不要一起去爬山？我看天气预报说周六".to_string();
            let edits = [
                ("typing", vec![cur.clone()]),
                ("backspace2", vec![take(n - 2)]),
                ("backspace10", vec![take(n - 10)]),
                (
                    "insert_near_end",
                    vec![format!("{}插入{}", take(n - 30), skip(n - 30))],
                ),
                (
                    "insert_middle",
                    vec![format!("{}插入{}", take(n / 2), skip(n / 2))],
                ),
                ("switch_box", vec![other.clone()]),
                ("switch_back", vec![other.clone(), cur.clone()]),
                // 连续改动：退格 10 个字再打回来，然后在倒数 30 个字处插字
                (
                    "retype_then_insert",
                    vec![
                        take(n - 10),
                        cur.clone(),
                        format!("{}插入{}", take(n - 30), skip(n - 30)),
                    ],
                ),
            ];
            // 窗口刚移动过：打到 620 字（第 600 字时窗口起点后移 150 字），再在倒数 30 个字处插字
            let shifted: String = long.chars().take(620).collect();
            let sn = shifted.chars().count();
            let shift_case = (
                "window_shift",
                vec![format!(
                    "{}插入{}",
                    shifted.chars().take(sn - 30).collect::<String>(),
                    shifted.chars().skip(sn - 30).collect::<String>()
                )],
            );
            for (id, steps) in edits.into_iter().chain(std::iter::once(shift_case)) {
                e.proc.stop("eval: fresh cache");
                let (head, typed) = if id == "window_shift" {
                    (
                        long.chars().take(500).collect::<String>(),
                        long.chars().skip(500).take(120).collect::<String>(),
                    )
                } else {
                    (head.clone(), typed.clone())
                };
                let mut typing = head.clone();
                e.prewarm_now(&Request {
                    before: typing.clone(),
                    ..Default::default()
                });
                for ch in typed.chars() {
                    typing.push(ch);
                    e.prewarm_now(&Request {
                        before: typing.clone(),
                        ..Default::default()
                    });
                }
                let (last, setup) = steps.split_last().unwrap();
                for s in setup {
                    e.prewarm_now(&Request {
                        before: s.clone(),
                        ..Default::default()
                    });
                }
                let t = e.probe_now(&Request {
                    before: last.clone(),
                    ..Default::default()
                });
                let v = serde_json::json!({
                    "id": id, "mode": "edit",
                    "prompt_tokens": t.map(|t| t.prompt_n),
                    "cached_tokens": t.map(|t| t.cache_n),
                    "prompt_ms": t.map(|t| t.prompt_ms),
                });
                writeln!(out, "{v}").unwrap();
            }
        }));
        e.proc.stop("eval done");
        if let Err(p) = result {
            std::panic::resume_unwind(p);
        }
    }
}
