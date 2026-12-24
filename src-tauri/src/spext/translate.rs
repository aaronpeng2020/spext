//! 翻译接进应用（M4，设计见 docs/m4.md）。逻辑在 `spext_core::translate`，这里只接 Handy：
//!
//! - **语音翻译**：模式设了目标语言（`Mode::target_language`）时，`modes::session_in` 把提示词换成虚拟的
//!   `spext_translate:<目标语言>`，`correction::process` 见到它转给 [`process_voice`]：
//!   规则层结果 → 一次 LLM 调用里校正 + 翻译（限时，按原文长度给时间）→ 翻译的输出检查 → 粘贴译文。
//!   原文已经是目标语言时只校正。翻译没成时：模型回了话但输出不能用 → 再发一次校正请求，粘贴校正后的原文；
//!   超时、请求失败、没配置 → 直接粘贴规则层结果。都提示「翻译失败，已输入原文」。
//! - **历史**：原文是 Handy 历史表里的 `transcription_text`，译文是 `post_processed_text`；
//!   翻译的情况另记一张表 `spext_entry_translations`。翻译过的条目不参与「从修改中学习」，
//!   词库统计用原文。
//! - **文字翻译**的快捷键和流程在 `translate_text.rs`。
//! - 启用了自建识别翻译服务时，两种翻译都由它做（`gateway`），不请求 LLM。
//!
//! 设置存在设置文件的独立键 `spext_translate` 下，不改 Handy 的 `AppSettings`。

use crate::actions::ProcessedTranscription;
use crate::notices::NoticeCode;
use crate::settings::AppSettings;
use log::{debug, warn};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use specta::Type;
use spext_core::correction::LlmResult;
use spext_core::prompt::PromptContext;
use spext_core::translate::{
    self as core, check, lang, prompt::TranslateContext, Detected, Failure, Target,
};
use std::future::Future;
use std::time::Duration;
use tauri::{AppHandle, Emitter};

use super::correction::{self, CorrectionRecord};
use super::defaults::CORRECT_PROMPT_ID;
use super::modes::Mode;

const STORE_KEY: &str = "spext_translate";

/// 翻译模式在会话里用的虚拟提示词 id 的前缀。
pub const PROMPT_PREFIX: &str = "spext_translate:";

/// 目标语言（用户自己填的语言名）最多几个字。
pub const MAX_TARGET_CHARS: usize = 40;

/// 全新安装自带的翻译模式「说中文出英文」。
pub const DEFAULT_MODE_ID: &str = "mode_translate_en";
pub const DEFAULT_MODE_TARGET: &str = "en";

/// 全新安装时翻译模式的快捷键。macOS：⌥⇧T（⌥T 打出 †、⌥⇧T 打出 ˇ，很少用；和 ⌥Space、⌥⇧Space、
/// ⌥⇧Z、⌥⇧E、⌥⇧S 都不冲突）。Windows / Linux：Ctrl+Alt+Shift+T（Ctrl+Shift+T 是浏览器的「重新打开标签页」，
/// Ctrl+Alt+T 是 Linux 的终端；三个修饰键一起几乎没有软件占用）。
#[cfg(target_os = "macos")]
pub const DEFAULT_MODE_SHORTCUT: &str = "option+shift+t";
#[cfg(not(target_os = "macos"))]
pub const DEFAULT_MODE_SHORTCUT: &str = "ctrl+alt+shift+t";

/// 文字翻译的设置。
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Type)]
pub struct TranslateSettings {
    /// 原文是「本国语言」（默认中文）时译成什么（默认英文）。
    #[serde(default = "default_foreign")]
    pub foreign: String,
    /// 原文是别的语言时译成什么（默认简体中文）。
    #[serde(default = "default_native")]
    pub native: String,
    /// 没有选中文字时翻译整个输入框（默认关）。
    #[serde(default)]
    pub whole_field_when_empty: bool,
    /// 时间预算的基础值（毫秒），再按原文长度往上加，见 `spext_core::translate::budget`。
    #[serde(default = "default_base")]
    pub base_timeout_ms: u64,
}

fn default_foreign() -> String {
    "en".into()
}
fn default_native() -> String {
    "zh-Hans".into()
}
fn default_base() -> u64 {
    core::DEFAULT_BASE_MS
}

impl Default for TranslateSettings {
    fn default() -> Self {
        Self {
            foreign: default_foreign(),
            native: default_native(),
            whole_field_when_empty: false,
            base_timeout_ms: default_base(),
        }
    }
}

impl TranslateSettings {
    fn normalized(self) -> Self {
        let lang_or = |v: &str, d: fn() -> String| match normalize_target(Some(v)) {
            Ok(Some(t)) => t,
            _ => d(),
        };
        Self {
            foreign: lang_or(&self.foreign, default_foreign),
            native: lang_or(&self.native, default_native),
            whole_field_when_empty: self.whole_field_when_empty,
            base_timeout_ms: self
                .base_timeout_ms
                .clamp(core::MIN_BASE_MS, core::MAX_BASE_MS),
        }
    }

    pub fn foreign_target(&self) -> Target {
        Target::parse(&self.foreign).unwrap_or_else(|| Target::parse("en").expect("en"))
    }

    pub fn native_target(&self) -> Target {
        Target::parse(&self.native).unwrap_or_else(|| Target::parse("zh-Hans").expect("zh"))
    }

    /// 文字翻译的方向：原文已经是「本国语言」就译成外语，否则译成本国语言。
    /// 本国语言是中文时，简繁都算中文（中文 → 外语）。
    pub fn direction(&self, source: &str) -> Target {
        let native = self.native_target();
        let detected = lang::detect(source);
        let is_native =
            lang::already_in(detected, &native) || (native.is_chinese() && detected.is_chinese());
        if is_native {
            self.foreign_target()
        } else {
            native
        }
    }
}

pub fn load_settings(app: &AppHandle) -> TranslateSettings {
    super::settings_store(app)
        .ok()
        .and_then(|s| s.get(STORE_KEY))
        .and_then(|v| serde_json::from_value::<TranslateSettings>(v).ok())
        .map(TranslateSettings::normalized)
        .unwrap_or_default()
}

#[tauri::command]
#[specta::specta]
pub fn get_translate_settings(app: AppHandle) -> TranslateSettings {
    load_settings(&app)
}

#[tauri::command]
#[specta::specta]
pub fn set_translate_settings(
    app: AppHandle,
    settings: TranslateSettings,
) -> Result<TranslateSettings, String> {
    let settings = settings.normalized();
    let store = super::settings_store(&app)?;
    store.set(
        STORE_KEY,
        serde_json::to_value(&settings).map_err(|e| e.to_string())?,
    );
    Ok(settings)
}

// ---------------------------------------------------------------------------
// 模式
// ---------------------------------------------------------------------------

/// 模式存的目标语言 → 会话里的虚拟提示词 id。
pub fn prompt_id_for(target: &str) -> String {
    format!("{PROMPT_PREFIX}{}", target.trim())
}

pub fn is_translate_prompt(id: &str) -> bool {
    id.starts_with(PROMPT_PREFIX)
}

/// 虚拟提示词 id → 目标语言。
pub fn target_of(prompt_id: &str) -> Option<Target> {
    Target::parse(prompt_id.strip_prefix(PROMPT_PREFIX)?)
}

/// 模式编辑页传来的目标语言：去掉首尾空白，内置语言换成代码（「英文」→ `en`），空的是「不翻译」。
pub fn normalize_target(value: Option<&str>) -> Result<Option<String>, String> {
    let Some(v) = value.map(str::trim).filter(|v| !v.is_empty()) else {
        return Ok(None);
    };
    if v.chars().count() > MAX_TARGET_CHARS {
        return Err(format!(
            "The target language can have at most {MAX_TARGET_CHARS} characters"
        ));
    }
    if v.chars().any(|c| c.is_control() || c == '<' || c == '>') {
        return Err("The target language contains invalid characters".into());
    }
    let target = Target::parse(v).ok_or("Invalid target language")?;
    Ok(Some(match target.code() {
        Some(code) => code.to_string(),
        None => v.to_string(),
    }))
}

/// 全新安装的翻译模式（快捷键由 `defaults` 加在 Handy 的 `bindings` 里）。
pub fn default_mode(app_language: &str, now: i64) -> Mode {
    let name = if app_language.to_lowercase().starts_with("zh") {
        "说中文出英文"
    } else {
        "Speak Chinese, Type English"
    };
    Mode {
        id: DEFAULT_MODE_ID.to_string(),
        name: name.to_string(),
        enabled: true,
        activation: None,
        model: None,
        post_process: true,
        prompt_id: None,
        target_language: Some(DEFAULT_MODE_TARGET.to_string()),
        updated_at: now,
    }
}

/// `defaults::apply_new_install_defaults` 里调用：给翻译模式加上快捷键。
pub fn add_new_install_binding(settings: &mut AppSettings) {
    settings.bindings.insert(
        DEFAULT_MODE_ID.to_string(),
        crate::settings::ShortcutBinding {
            id: DEFAULT_MODE_ID.to_string(),
            name: "Speak Chinese, Type English".to_string(),
            description: String::new(),
            default_binding: DEFAULT_MODE_SHORTCUT.to_string(),
            current_binding: DEFAULT_MODE_SHORTCUT.to_string(),
        },
    );
}

// ---------------------------------------------------------------------------
// 历史
// ---------------------------------------------------------------------------

pub const TRANSLATED: &str = "translated";
pub const SAME_LANGUAGE: &str = "same_language";
pub const FALLBACK: &str = "fallback";

/// 一条语音翻译的结果（存进历史）。
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Type)]
pub struct TranslationRecord {
    /// 目标语言（代码或用户填的语言名）
    pub target: String,
    /// 判断出的原文语言（`zh-Hans`、`en`…）
    pub source_lang: Option<String>,
    /// `translated`（粘贴了译文）、`same_language`（原文已经是目标语言，只校正）、`fallback`（翻译没成，粘贴了原文）
    pub status: String,
    /// 没成的原因，见 `spext_core::translate::Failure::code`
    pub reason: Option<String>,
    /// 翻译请求用了多久（没发请求时为空）
    pub latency_ms: Option<u64>,
    /// 退回时粘贴的是校正过的原文
    #[serde(default)]
    pub corrected: bool,
}

pub(super) const TABLE_SQL: &str = "CREATE TABLE IF NOT EXISTS spext_entry_translations (
    file_name TEXT PRIMARY KEY,
    target TEXT NOT NULL,
    source_lang TEXT,
    status TEXT NOT NULL,
    reason TEXT,
    latency_ms INTEGER,
    corrected INTEGER NOT NULL DEFAULT 0
)";

/// 历史里的校正表该记什么：只翻译了的不记校正（翻译和校正是一次调用），只校正了的照常记。
pub(super) fn correction_row(c: Option<&CorrectionRecord>) -> Option<&CorrectionRecord> {
    let c = c?;
    match &c.translation {
        Some(t) if t.status != SAME_LANGUAGE => None,
        _ => Some(c),
    }
}

pub(super) fn record_in(
    conn: &Connection,
    file_name: &str,
    t: Option<&TranslationRecord>,
) -> rusqlite::Result<()> {
    match t {
        Some(t) => conn.execute(
            "INSERT OR REPLACE INTO spext_entry_translations (file_name, target, source_lang, status, reason, latency_ms, corrected) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![file_name, t.target, t.source_lang, t.status, t.reason, t.latency_ms.map(|v| v as i64), t.corrected],
        )?,
        None => conn.execute(
            "DELETE FROM spext_entry_translations WHERE file_name = ?1",
            params![file_name],
        )?,
    };
    Ok(())
}

pub(super) fn read_in(
    conn: &Connection,
    file_name: &str,
) -> rusqlite::Result<Option<TranslationRecord>> {
    conn.query_row(
        "SELECT target, source_lang, status, reason, latency_ms, corrected FROM spext_entry_translations WHERE file_name = ?1",
        params![file_name],
        |row| {
            Ok(TranslationRecord {
                target: row.get(0)?,
                source_lang: row.get(1)?,
                status: row.get(2)?,
                reason: row.get(3)?,
                latency_ms: row.get::<_, Option<i64>>(4)?.map(|v| v.max(0) as u64),
                corrected: row.get(5)?,
            })
        },
    )
    .optional()
}

/// 这条历史粘贴的是不是译文（「从修改中学习」跳过它：改的是译文，和识别错字无关）。
pub fn was_translated(app: &AppHandle, file_name: &str) -> bool {
    super::history::open(app)
        .and_then(|conn| read_in(&conn, file_name).ok().flatten())
        .is_some_and(|t| t.status == TRANSLATED)
}

/// 历史列表里每条显示的翻译状态。
#[tauri::command]
#[specta::specta]
pub fn get_history_translation(app: AppHandle, file_name: String) -> Option<TranslationRecord> {
    let conn = super::history::open(&app)?;
    read_in(&conn, &file_name)
        .map_err(|e| warn!("Failed to read the translation of a history entry: {e}"))
        .ok()
        .flatten()
}

/// 粘贴后要提示什么：翻译没成用「翻译失败，已输入原文」，其他照 Handy 的「后处理失败」。
pub fn fallback_notice(c: Option<&CorrectionRecord>) -> NoticeCode {
    match c.and_then(|c| c.translation.as_ref()) {
        Some(t) if t.status == FALLBACK => NoticeCode::TranslationFailed,
        _ => NoticeCode::PostProcessFailed,
    }
}

// ---------------------------------------------------------------------------
// 语音翻译
// ---------------------------------------------------------------------------

/// 悬浮窗：开始翻译时告诉它目标语言和原文（识别引擎没有流式中间结果，松开后才有原文）。
pub const OVERLAY_EVENT: &str = "spext-overlay-translate";

#[derive(Serialize, Clone, Debug, Type)]
pub struct OverlayTranslate {
    pub target: String,
    pub source: String,
}

pub(super) fn announce(app: &AppHandle, target: &str, source: &str) {
    let payload = OverlayTranslate {
        target: target.to_string(),
        source: source.chars().take(200).collect(),
    };
    if let Err(e) = app.emit_to("recording_overlay", OVERLAY_EVENT, payload) {
        debug!("Failed to send the translation to the overlay: {e}");
    }
}

/// 存的目标值（代码或语言名），记进历史和发给悬浮窗用。
fn target_value(t: &Target) -> String {
    t.code()
        .map(str::to_string)
        .unwrap_or_else(|| t.name.clone())
}

/// 一次语音翻译的记录（存进历史）。
pub(super) fn record(
    target: &Target,
    source: Detected,
    status: &str,
    failure: Option<Failure>,
    latency: Option<Duration>,
) -> TranslationRecord {
    TranslationRecord {
        target: target_value(target),
        source_lang: Some(source.code().to_string()),
        status: status.to_string(),
        reason: failure.map(|f| f.code().to_string()),
        latency_ms: latency.map(|d| d.as_millis() as u64),
        corrected: false,
    }
}

/// 翻译成了：粘贴译文。`prompt` 是用的系统提示词（自建服务没有）。
pub(super) fn translated(
    text: String,
    prompt: Option<String>,
    rec: TranslationRecord,
) -> ProcessedTranscription {
    ProcessedTranscription {
        final_text: text.clone(),
        post_processed_text: Some(text),
        post_process_prompt: prompt,
        post_process_failed: false,
        spext_correction: Some(CorrectionRecord {
            status: TRANSLATED.into(),
            reason: None,
            latency_ms: rec.latency_ms,
            translation: Some(rec),
        }),
    }
}

/// 校正用的规则：设置里 SPEXT 校正提示词的内容（用户可能改过），没有就用内置的。
fn correction_rules(settings: &AppSettings) -> String {
    settings
        .post_process_prompts
        .iter()
        .find(|p| p.id == CORRECT_PROMPT_ID)
        .map(|p| p.prompt.clone())
        .unwrap_or_else(|| spext_core::prompt::DEFAULT_RULES.to_string())
}

/// `correction::process` 里调用：这次的提示词是翻译的虚拟 id 时由这里处理。
pub(super) async fn process_voice(
    app: &AppHandle,
    settings: &AppSettings,
    rule_text: &str,
) -> Option<ProcessedTranscription> {
    let target = target_of(settings.post_process_selected_prompt_id.as_deref()?)?;
    announce(app, &target_value(&target), rule_text);
    if let Some(gateway) = super::gateway::active(app) {
        let rules = correction_rules(settings);
        let terms = super::lexicon::latin_terms(rule_text, settings);
        return Some(super::gateway::voice(&gateway, &rules, rule_text, &target, &terms).await);
    }
    let base_ms = load_settings(app).base_timeout_ms;
    let correction_budget = Duration::from_millis(correction::load_settings(app).timeout_ms);
    let context = TranslateContext {
        terms: super::lexicon::latin_terms(rule_text, settings),
        hints: super::lexicon::hints(rule_text, settings).hints,
    };
    Some(
        run_voice(
            settings,
            rule_text,
            &target,
            context,
            base_ms,
            correction_budget,
            correction::request,
        )
        .await,
    )
}

/// [`process_voice`] 的主体，发请求的函数可以换掉（测试、评测用）。
pub(super) async fn run_voice<R, F>(
    settings: &AppSettings,
    rule_text: &str,
    target: &Target,
    context: TranslateContext,
    base_ms: u64,
    correction_budget: Duration,
    send: R,
) -> ProcessedTranscription
where
    R: Fn(AppSettings, String, String) -> F,
    F: Future<Output = LlmResult> + Send + 'static,
{
    let detected = lang::detect(rule_text);
    let record = |status: &str, failure: Option<Failure>, latency: Option<Duration>| {
        record(target, detected, status, failure, latency)
    };
    let correct = |hints| {
        let rules = correction_rules(settings);
        let send = &send;
        async move {
            correction::run(
                settings,
                rule_text,
                &rules,
                &PromptContext { hints },
                correction_budget,
                send,
            )
            .await
        }
    };

    // 已经是目标语言：只校正。中文用校正那条路（为中文调过）；别的语言校正的提示词管不了
    // （英文里的 uh、改口它不动），用翻译的提示词「整理成同一种语言」，没成再走校正。
    if lang::already_in(detected, target) {
        debug!(
            "Translation skipped: the text is already in {}",
            target.name
        );
        if !target.is_chinese() && super::llm::provider_ready(settings) {
            let req = core::prompt::voice(target, rule_text, &context);
            let protected = check::protected_terms(rule_text, &context.terms);
            let system = req.system.clone();
            let (result, elapsed) = correction::within_budget(
                correction_budget,
                send(settings.clone(), req.system, req.user),
            )
            .await;
            if let Ok(text) = core::finish(rule_text, target, &protected, &system, result) {
                let mut t = record(SAME_LANGUAGE, None, Some(elapsed));
                t.corrected = true;
                let status = if text == rule_text {
                    "unchanged"
                } else {
                    "corrected"
                };
                return ProcessedTranscription {
                    final_text: text.clone(),
                    post_processed_text: Some(text),
                    post_process_prompt: Some(system),
                    post_process_failed: false,
                    spext_correction: Some(CorrectionRecord {
                        status: status.into(),
                        reason: None,
                        latency_ms: Some(elapsed.as_millis() as u64),
                        translation: Some(t),
                    }),
                };
            }
        }
        let mut p = correct(context.hints).await;
        if let Some(c) = p.spext_correction.as_mut() {
            c.translation = Some(record(SAME_LANGUAGE, None, None));
        }
        return p;
    }

    if !super::llm::provider_ready(settings) {
        debug!("Translation skipped: no LLM provider is set up");
        return raw_fallback(
            rule_text,
            record(FALLBACK, Some(Failure::NotConfigured), None),
        );
    }

    let req = core::prompt::voice(target, rule_text, &context);
    let protected = check::protected_terms(rule_text, &context.terms);
    let system = req.system.clone();
    let budget = core::budget(rule_text, base_ms);
    let (result, elapsed) =
        correction::within_budget(budget, send(settings.clone(), req.system, req.user)).await;
    match core::finish(rule_text, target, &protected, &system, result) {
        Ok(text) => {
            debug!("Translated to {} in {:?}", target.name, elapsed);
            translated(text, Some(system), record(TRANSLATED, None, Some(elapsed)))
        }
        Err(failure) => {
            warn!(
                "Translation fell back to the original after {:?}: {}",
                elapsed,
                failure.code()
            );
            let mut rec = record(FALLBACK, Some(failure), Some(elapsed));
            if !failure.llm_answered() {
                return raw_fallback(rule_text, rec);
            }
            // 模型回了话、只是这次的译文不能用：再要一次校正，粘贴校正后的原文
            let mut p = correct(context.hints).await;
            rec.corrected = p.post_processed_text.is_some();
            p.post_process_failed = true;
            match p.spext_correction.as_mut() {
                Some(c) => c.translation = Some(rec),
                None => {
                    p.spext_correction = Some(CorrectionRecord {
                        status: FALLBACK.into(),
                        reason: None,
                        latency_ms: None,
                        translation: Some(rec),
                    })
                }
            }
            p
        }
    }
}

/// 翻译没成、也不再校正：粘贴规则层结果。
fn raw_fallback(rule_text: &str, rec: TranslationRecord) -> ProcessedTranscription {
    ProcessedTranscription {
        final_text: rule_text.to_string(),
        post_processed_text: None,
        post_process_prompt: None,
        post_process_failed: true,
        spext_correction: Some(CorrectionRecord {
            status: FALLBACK.into(),
            reason: rec.reason.clone(),
            latency_ms: rec.latency_ms,
            translation: Some(rec),
        }),
    }
}

// ---------------------------------------------------------------------------
// 文字翻译用的一次请求
// ---------------------------------------------------------------------------

/// 翻译一段选中的文字（长文由 `selection::run` 分段后逐段调用）。
pub(super) async fn translate_text<R, F>(
    settings: &AppSettings,
    text: &str,
    target: &Target,
    terms: &[String],
    base_ms: u64,
    send: R,
) -> Result<String, Failure>
where
    R: FnOnce(AppSettings, String, String) -> F,
    F: Future<Output = LlmResult> + Send + 'static,
{
    if !super::llm::provider_ready(settings) {
        return Err(Failure::NotConfigured);
    }
    let context = TranslateContext {
        terms: terms.to_vec(),
        hints: Vec::new(),
    };
    let req = core::prompt::text(target, text, &context);
    let protected = check::protected_terms(text, terms);
    let system = req.system.clone();
    let (result, elapsed) = correction::within_budget(
        core::budget(text, base_ms),
        send(settings.clone(), req.system, req.user),
    )
    .await;
    let out = core::finish(text.trim(), target, &protected, &system, result);
    debug!(
        "Text translation to {} in {:?}: {}",
        target.name,
        elapsed,
        out.as_ref().map_or_else(|f| f.code(), |_| "ok")
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::get_default_settings;
    use std::sync::{Arc, Mutex};

    fn ready_settings() -> AppSettings {
        let mut s = get_default_settings();
        super::super::defaults::apply_new_install_defaults(&mut s);
        s.post_process_provider_id = "custom".into();
        s.post_process_models
            .insert("custom".into(), "qwen3.5-4b".into());
        s
    }

    fn en() -> Target {
        Target::parse("en").unwrap()
    }

    type Reply = std::pin::Pin<Box<dyn Future<Output = LlmResult> + Send>>;

    /// 依次给出预先排好的回复，记下每次请求的系统消息。
    #[allow(clippy::type_complexity)]
    fn scripted(
        replies: Vec<LlmResult>,
    ) -> (
        impl Fn(AppSettings, String, String) -> Reply,
        Arc<Mutex<Vec<String>>>,
    ) {
        let replies = Arc::new(Mutex::new(
            replies
                .into_iter()
                .collect::<std::collections::VecDeque<_>>(),
        ));
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = seen.clone();
        let send = move |_: AppSettings, system: String, _user: String| {
            log.lock().unwrap().push(system);
            let r = replies
                .lock()
                .unwrap()
                .pop_front()
                .unwrap_or(LlmResult::Failed);
            Box::pin(async move { r }) as Reply
        };
        (send, seen)
    }

    async fn voice(
        text: &str,
        target: &Target,
        replies: Vec<LlmResult>,
    ) -> (ProcessedTranscription, Vec<String>) {
        let (send, seen) = scripted(replies);
        let p = run_voice(
            &ready_settings(),
            text,
            target,
            TranslateContext::default(),
            1000,
            Duration::from_millis(500),
            send,
        )
        .await;
        let systems = seen.lock().unwrap().clone();
        (p, systems)
    }

    fn translation(p: &ProcessedTranscription) -> TranslationRecord {
        p.spext_correction
            .as_ref()
            .unwrap()
            .translation
            .clone()
            .unwrap()
    }

    #[tokio::test]
    async fn a_good_translation_is_pasted() {
        let (p, systems) = voice(
            "我们明天下午三点开会",
            &en(),
            vec![LlmResult::Output(
                "We have a meeting at 3 p.m. tomorrow.".into(),
            )],
        )
        .await;
        assert_eq!(p.final_text, "We have a meeting at 3 p.m. tomorrow.");
        assert_eq!(
            p.post_processed_text.as_deref(),
            Some(p.final_text.as_str())
        );
        assert!(!p.post_process_failed);
        let t = translation(&p);
        assert_eq!(
            (t.status.as_str(), t.source_lang.as_deref()),
            (TRANSLATED, Some("zh-Hans"))
        );
        assert_eq!(systems.len(), 1);
        assert!(systems[0].contains("翻译成英文"));
        // 历史里不记校正
        assert!(correction_row(p.spext_correction.as_ref()).is_none());
        assert_eq!(
            fallback_notice(p.spext_correction.as_ref()),
            NoticeCode::PostProcessFailed
        );
    }

    #[tokio::test]
    async fn a_bad_translation_falls_back_to_the_corrected_original() {
        // 第一次：模型回答了问题（不是译文）；第二次：校正
        let (p, systems) = voice(
            "你能帮我看一下这个问题吗",
            &en(),
            vec![
                LlmResult::Output("你好！当然可以，请把问题发给我。".into()),
                LlmResult::Output("你能帮我看一下这个问题吗？".into()),
            ],
        )
        .await;
        assert_eq!(systems.len(), 2);
        assert_eq!(p.final_text, "你能帮我看一下这个问题吗？");
        assert!(p.post_process_failed);
        let t = translation(&p);
        assert_eq!(t.status, FALLBACK);
        assert!(t.corrected);
        assert!(t.reason.is_some());
        assert_eq!(
            fallback_notice(p.spext_correction.as_ref()),
            NoticeCode::TranslationFailed
        );
    }

    #[tokio::test]
    async fn timeouts_paste_the_rule_text_without_a_second_request() {
        let (p, systems) = voice("我们明天开会", &en(), vec![LlmResult::Timeout]).await;
        assert_eq!(systems.len(), 1);
        assert_eq!(p.final_text, "我们明天开会");
        assert_eq!(p.post_processed_text, None);
        assert!(p.post_process_failed);
        let t = translation(&p);
        assert_eq!(
            (t.status.as_str(), t.reason.as_deref(), t.corrected),
            (FALLBACK, Some("timeout"), false)
        );
        assert_eq!(
            fallback_notice(p.spext_correction.as_ref()),
            NoticeCode::TranslationFailed
        );
    }

    #[tokio::test]
    async fn text_already_in_the_target_is_only_corrected() {
        // 英文：用翻译的提示词整理成英文（校正的提示词不管 uh、改口）
        let (p, systems) = voice(
            "uh we meet tomorrow",
            &en(),
            vec![LlmResult::Output("We meet tomorrow.".into())],
        )
        .await;
        assert_eq!(systems.len(), 1);
        assert!(systems[0].contains("本来就是"));
        assert_eq!(p.final_text, "We meet tomorrow.");
        let t = translation(&p);
        assert_eq!(t.status, SAME_LANGUAGE);
        assert!(t.corrected);
        // 只校正的照常记校正（粘贴原文、学习都按校正算）
        assert!(correction_row(p.spext_correction.as_ref()).is_some());

        // 整理没过检查：再走校正那条路
        let (p, systems) = voice(
            "uh we meet tomorrow",
            &en(),
            vec![
                LlmResult::Output("".into()),
                LlmResult::Output("We meet tomorrow.".into()),
            ],
        )
        .await;
        assert_eq!(systems.len(), 2);
        assert!(!systems[1].contains("翻译器"));
        assert_eq!(translation(&p).status, SAME_LANGUAGE);

        // 中文：直接走校正（为中文调过的那条路）
        let zh = Target::parse("zh-Hans").unwrap();
        let (p, systems) = voice(
            "嗯我们明天开会",
            &zh,
            vec![LlmResult::Output("我们明天开会。".into())],
        )
        .await;
        assert_eq!(systems.len(), 1);
        assert!(!systems[0].contains("翻译器"));
        assert_eq!(translation(&p).status, SAME_LANGUAGE);
    }

    #[tokio::test]
    async fn no_provider_means_no_request() {
        let (send, seen) = scripted(vec![]);
        let p = run_voice(
            &get_default_settings(),
            "我们明天开会",
            &en(),
            TranslateContext::default(),
            1000,
            Duration::from_millis(500),
            send,
        )
        .await;
        assert!(seen.lock().unwrap().is_empty());
        assert_eq!(p.final_text, "我们明天开会");
        assert_eq!(translation(&p).reason.as_deref(), Some("not_configured"));
    }

    #[tokio::test]
    async fn terms_are_kept_as_written() {
        let (send, _) = scripted(vec![LlmResult::Output(
            "Use Spext to run qwen3-asr.".into(),
        )]);
        let p = run_voice(
            &ready_settings(),
            "用 SPEXT 跑 Qwen3-ASR",
            &en(),
            TranslateContext {
                terms: vec!["SPEXT".into(), "Qwen3-ASR".into()],
                hints: vec![],
            },
            1000,
            Duration::from_millis(500),
            send,
        )
        .await;
        assert_eq!(p.final_text, "Use SPEXT to run Qwen3-ASR.");
    }

    #[test]
    fn targets_are_normalized() {
        assert_eq!(normalize_target(Some(" 英文 ")), Ok(Some("en".into())));
        assert_eq!(normalize_target(Some("JA")), Ok(Some("ja".into())));
        assert_eq!(normalize_target(Some("泰语")), Ok(Some("泰语".into())));
        assert_eq!(normalize_target(Some("")), Ok(None));
        assert_eq!(normalize_target(None), Ok(None));
        assert!(normalize_target(Some("<x>")).is_err());
        assert_eq!(target_of(&prompt_id_for("en")).unwrap().code(), Some("en"));
        assert!(target_of("spext_correct_zh").is_none());
    }

    #[test]
    fn text_direction_follows_the_two_languages() {
        let s = TranslateSettings::default();
        assert_eq!(s.direction("帮我看一下这个 PR").code(), Some("en"));
        assert_eq!(
            s.direction("Can you review this PR?").code(),
            Some("zh-Hans")
        );
        assert_eq!(s.direction("請幫我看一下").code(), Some("en"));
        assert_eq!(
            s.direction("明日の会議は何時ですか").code(),
            Some("zh-Hans")
        );
        let ja = TranslateSettings {
            foreign: "ja".into(),
            ..TranslateSettings::default()
        };
        assert_eq!(ja.direction("明天开会").code(), Some("ja"));
        let broken = TranslateSettings {
            foreign: "".into(),
            native: "<>".into(),
            whole_field_when_empty: true,
            base_timeout_ms: 1,
        }
        .normalized();
        assert_eq!(broken.foreign, "en");
        assert_eq!(broken.native, "zh-Hans");
        assert_eq!(broken.base_timeout_ms, core::MIN_BASE_MS);
    }

    #[test]
    fn records_round_trip_in_the_history_db() {
        let dir = std::env::temp_dir().join(format!("spext-translate-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir_all(&dir).unwrap();
        let conn = super::super::history::open_at(&dir.join("history.db")).unwrap();
        let rec = TranslationRecord {
            target: "en".into(),
            source_lang: Some("zh-Hans".into()),
            status: TRANSLATED.into(),
            reason: None,
            latency_ms: Some(812),
            corrected: false,
        };
        record_in(&conn, "a.wav", Some(&rec)).unwrap();
        assert_eq!(read_in(&conn, "a.wav").unwrap(), Some(rec));
        record_in(&conn, "a.wav", None).unwrap();
        assert_eq!(read_in(&conn, "a.wav").unwrap(), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 每个没成的原因在界面上都有中英文说明（src/spext/locales 的 spext.translate.reason.*）。
    #[test]
    fn every_failure_reason_is_translated() {
        for locale in [
            include_str!("../../../src/spext/locales/zh.json"),
            include_str!("../../../src/spext/locales/en.json"),
        ] {
            let json: serde_json::Value = serde_json::from_str(locale).unwrap();
            for f in Failure::ALL {
                assert!(
                    json["translate"]["reason"][f.code()].is_string(),
                    "{}",
                    f.code()
                );
            }
        }
    }

    /// 评测集走应用内置 LLM 的完整路径（M4，docs/m4.md「评测」）：规则层 → 词库术语 →
    /// 语音翻译（`run_voice`）或文字翻译（`translate_text`）→ 翻译的输出检查。
    /// 由 `eval/translation/run.py --backend app` 调用，默认忽略。环境变量同 `correction::e2e_local_llm_eval`，另有：
    ///
    /// - `SPEXT_EVAL_CASES`：eval/translation/cases.jsonl（每条有 `kind`：voice / text，`target`，`input`，可选 `terms`）
    /// - `SPEXT_EVAL_BASE_MS`：时间预算的基础值（默认 30000，算分时再按应用的预算截）
    #[test]
    #[ignore]
    fn e2e_translate_eval() {
        use spext_core::rules::{self, RuleOptions};
        use std::io::Write;
        use std::time::Instant;
        let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
        let server = env("SPEXT_LLAMA_SERVER").expect("SPEXT_LLAMA_SERVER");
        let models = env("SPEXT_LLM_EVAL_MODELS_DIR").expect("SPEXT_LLM_EVAL_MODELS_DIR");
        let model = env("SPEXT_LLM_EVAL_MODEL").unwrap_or_else(|| "qwen3.5-4b".into());
        let gpu = env("SPEXT_LLM_EVAL_GPU").as_deref() != Some("0");
        let cases =
            std::fs::read_to_string(env("SPEXT_EVAL_CASES").expect("SPEXT_EVAL_CASES")).unwrap();
        let base_ms: u64 = env("SPEXT_EVAL_BASE_MS")
            .and_then(|v| v.parse().ok())
            .unwrap_or(30_000);
        let mut out =
            std::fs::File::create(env("SPEXT_EVAL_OUT").expect("SPEXT_EVAL_OUT")).unwrap();

        let local = super::super::local_llm::PROVIDER_ID;
        super::super::local_llm::install_for_eval(server.into(), models.into(), gpu);
        let mut s = ready_settings();
        super::super::local_llm::ensure_provider(&mut s);
        s.post_process_provider_id = local.into();
        s.post_process_models.insert(local.into(), model.clone());
        assert!(
            super::super::llm::provider_ready(&s),
            "model {model} not found"
        );

        // 记下每次请求模型的原输出（算输出检查的误拦、漏放用），请求本身照应用的路径走
        let raws: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let send = |s: AppSettings, sys: String, user: String| {
            let raws = raws.clone();
            async move {
                let r = correction::request(s, sys, user).await;
                if let LlmResult::Output(o) = &r {
                    raws.lock().unwrap().push(o.clone());
                }
                r
            }
        };
        let mut one = |c: &serde_json::Value| {
            raws.lock().unwrap().clear();
            let id = c["id"].as_str().unwrap();
            let input = c["input"].as_str().unwrap();
            let target = Target::parse(c["target"].as_str().unwrap()).unwrap();
            let terms: Vec<String> = c["terms"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|t| t.as_str().map(String::from))
                        .collect()
                })
                .unwrap_or_default();
            // 词库里只有这条用例自己的术语：和应用一样，只给原文里出现的
            let present: Vec<String> = terms
                .iter()
                .filter(|t| input.to_lowercase().contains(&t.to_lowercase()))
                .cloned()
                .collect();
            let started = Instant::now();
            let line = if c["kind"] == "text" {
                // 和 selection::run 一样：长文分段逐段翻译，任何一段失败整体失败
                let body = input.trim();
                let pieces = core::chunk::split(body, core::selection::CHUNK_CHARS);
                let mut parts = Vec::new();
                let mut failure = None;
                let mut piece_ms = Vec::new();
                for p in &pieces {
                    let t0 = Instant::now();
                    let r = tauri::async_runtime::block_on(translate_text(
                        &s, &p.text, &target, &present, base_ms, send,
                    ));
                    piece_ms.push(t0.elapsed().as_millis() as u64);
                    match r {
                        Ok(t) => parts.push(t),
                        Err(f) => {
                            failure = Some(f);
                            break;
                        }
                    }
                }
                let cjk = matches!(
                    target.family(),
                    Some(lang::Family::Chinese(_) | lang::Family::Japanese)
                );
                let text = failure
                    .is_none()
                    .then(|| core::chunk::join(&pieces, &parts, cjk));
                serde_json::json!({
                    "id": id, "text": text, "status": if failure.is_none() { TRANSLATED } else { FALLBACK },
                    "reason": failure.map(|f| f.code()), "ms": started.elapsed().as_millis() as u64,
                    "piece_ms": piece_ms, "pieces": pieces.len(), "units": lang::units(body),
                    "raw": raws.lock().unwrap().first().cloned(),
                })
            } else {
                let rule_text = rules::apply(input, &RuleOptions::default());
                let p = tauri::async_runtime::block_on(run_voice(
                    &s,
                    &rule_text,
                    &target,
                    TranslateContext {
                        terms: present,
                        hints: vec![],
                    },
                    base_ms,
                    Duration::from_millis(30_000),
                    send,
                ));
                let t = translation(&p);
                serde_json::json!({
                    "id": id, "rule_text": rule_text, "text": p.final_text, "status": t.status,
                    "reason": t.reason, "corrected": t.corrected,
                    "ms": t.latency_ms.unwrap_or(started.elapsed().as_millis() as u64),
                    "total_ms": started.elapsed().as_millis() as u64,
                    "units": lang::units(&rule_text),
                    "raw": raws.lock().unwrap().first().cloned(),
                })
            };
            eprintln!(
                "{id} {:>6}ms {} {}",
                line["ms"], line["status"], line["text"]
            );
            writeln!(out, "{line}").unwrap();
        };
        super::super::local_llm::stop_for_eval();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            // 冷启动，不计
            one(
                &serde_json::json!({"id": "__cold__", "kind": "voice", "target": "en", "input": "你好"}),
            );
            for line in cases.lines().filter(|l| !l.trim().is_empty()) {
                one(&serde_json::from_str(line).unwrap());
            }
        }));
        super::super::local_llm::stop_for_eval();
        if let Err(e) = result {
            std::panic::resume_unwind(e);
        }
    }
}
