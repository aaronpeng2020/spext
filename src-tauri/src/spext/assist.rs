//! 联想补全接到真实的输入框上（M3 工作包 2）：应用这一侧的接线。
//!
//! - 状态机、按键决定、应用策略、写入校验都在 `spext_core::autocomplete::assist`（纯逻辑，有单元测试）；
//! - macOS 的四个 trait 在 `assist_mac.rs`；Windows 的在 `crates/spext-assist-win`（工作包 3，实验性：只在 CI 的
//!   虚拟机上验证过）；别的平台不支持；
//! - 这里：设置 → [`Config`]、按总开关启停、权限状态、诊断、设置页的命令。
//!
//! 规矩：测试能走到的代码不持有、不调用 `AppHandle`（Windows 上测试程序一链接 Tauri 的窗口运行时就
//! `STATUS_ENTRYPOINT_NOT_FOUND`，见工作包 1）。`AppHandle` 只在 [`init`] 里用来做闭包。

use super::autocomplete::{self, AutocompleteSettings};
use serde::Serialize;
use specta::Type;
use spext_core::autocomplete::assist::control::{self, Config};
use spext_core::autocomplete::assist::keys::{sanitize_bindings, Binding};
use spext_core::autocomplete::assist::policy::AppPolicy;
#[cfg(any(target_os = "macos", target_os = "windows"))]
use spext_core::autocomplete::assist::runner::{Assist, Hooks, Platform, Status};
use spext_core::autocomplete::assist::{Completer, Offer, Proposal, Request};
use std::sync::Mutex;
#[cfg(any(target_os = "macos", target_os = "windows"))]
use std::sync::OnceLock;
use tauri::AppHandle;

/// 这个平台支持接到真实的输入框上。
pub const SUPPORTED: bool = cfg!(any(target_os = "macos", target_os = "windows"));

/// 这个平台的实现是实验性的（Windows：只在 GitHub Actions 的虚拟机上验证过，见 docs/m3.md 工作包 3）。
pub const EXPERIMENTAL: bool = cfg!(target_os = "windows");

/// 平台名（设置页按它显示键名、说明）。
pub const PLATFORM: &str = if cfg!(target_os = "macos") {
    "macos"
} else if cfg!(target_os = "windows") {
    "windows"
} else {
    "other"
};

/// 设置里的键名 → 键。不认识的用 `fallback`。
pub fn binding_from(code: &str, fallback: Binding) -> Binding {
    serde_json::from_value(serde_json::Value::String(code.trim().to_string())).unwrap_or(fallback)
}

/// 设置 → 状态机的配置。
pub fn config_from(s: &AutocompleteSettings) -> Config {
    let (accept, word) = sanitize_bindings(
        binding_from(&s.accept_key, Binding::Tab),
        binding_from(&s.word_key, Binding::AltRight),
    );
    Config {
        pause_ms: u64::from(s.pause_ms).clamp(control::MIN_PAUSE_MS, control::MAX_PAUSE_MS),
        accept,
        word,
        apps: AppPolicy {
            dev_apps: s.dev_apps,
            blocked: s
                .blocked_apps
                .iter()
                .map(|a| a.trim().to_string())
                .filter(|a| !a.is_empty())
                .collect(),
        },
        electron_ax: s.electron_ax,
        chrome_ax: s.chrome_ax,
        // Windows 上中文输入法（微软拼音）不吞合成的 Unicode 按键（CI 实测），不借剪贴板
        paste_when_cjk: !cfg!(target_os = "windows"),
        ..Config::default()
    }
}

/// 把设置整理成合法的值（设置页存之前）。
pub fn sanitize(s: &mut AutocompleteSettings) {
    let (accept, word) = sanitize_bindings(
        binding_from(&s.accept_key, Binding::Tab),
        binding_from(&s.word_key, Binding::AltRight),
    );
    let code = |b: Binding| {
        serde_json::to_value(b)
            .ok()
            .and_then(|v| v.as_str().map(str::to_string))
            .unwrap_or_default()
    };
    s.accept_key = code(accept);
    s.word_key = code(word);
    s.pause_ms = (u64::from(s.pause_ms).clamp(control::MIN_PAUSE_MS, control::MAX_PAUSE_MS)) as u32;
    let mut seen = Vec::new();
    for a in s.blocked_apps.iter().map(|a| a.trim()) {
        if !a.is_empty() && !seen.iter().any(|x: &String| x.eq_ignore_ascii_case(a)) {
            seen.push(a.to_string());
        }
    }
    s.blocked_apps = seen;
}

/// 续写引擎（`autocomplete.rs`）接成 [`Completer`]。
pub struct EngineCompleter;

fn to_engine(req: &Request) -> autocomplete::Request {
    autocomplete::Request {
        before: req.before.clone(),
        after: req.after.clone(),
        app: req.app.clone(),
    }
}

impl Completer for EngineCompleter {
    fn prewarm(&self, req: &Request) {
        autocomplete::prewarm(&to_engine(req));
    }

    fn suggest(&self, req: &Request) -> Proposal {
        let a = autocomplete::suggest(&to_engine(req));
        Proposal {
            result: a.result.map(|s| Offer {
                text: s.text,
                words: s.words,
                confidence: s.confidence,
            }),
            total_ms: a.timings.total_ms,
            first_piece_ms: a.timings.first_piece_ms,
        }
    }

    fn cancel(&self) {
        autocomplete::cancel();
    }

    fn accepted(&self, req: &Request, text: &str) {
        autocomplete::accepted(&to_engine(req), text);
    }
}

// ---------------------------------------------------------------------------
// 启停
// ---------------------------------------------------------------------------

#[cfg(any(target_os = "macos", target_os = "windows"))]
type Factory = Box<dyn Fn() -> (Platform, Hooks) + Send + Sync>;

#[cfg(any(target_os = "macos", target_os = "windows"))]
static FACTORY: OnceLock<Factory> = OnceLock::new();

struct Slot {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    assist: Option<Assist>,
    diagnostics: bool,
}

static SLOT: Mutex<Slot> = Mutex::new(Slot {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    assist: None,
    diagnostics: false,
});

/// 启动时调用（`autocomplete::init` 末尾）：准备好平台实现；总开关开着就启动。
pub fn init(app: &AppHandle) {
    #[cfg(target_os = "macos")]
    {
        use crate::managers::audio::AudioRecordingManager;
        use std::sync::Arc;
        use tauri::Manager;
        let recorder = app
            .try_state::<Arc<AudioRecordingManager>>()
            .map(|s| s.inner().clone());
        let _ = FACTORY.set(Box::new(move || {
            let own_pid = std::process::id() as i64;
            let recorder = recorder.clone();
            let platform = Platform {
                reader: Box::new(super::assist_mac::MacReader::new()),
                ghost: Box::new(super::assist_mac::MacGhost),
                interceptor: Box::new(super::assist_mac::MacTap::new(own_pid)),
                writer: Box::new(super::assist_mac::MacWriter),
            };
            let hooks = Hooks {
                completer: Arc::new(EngineCompleter),
                recording: Box::new(move || recorder.as_ref().is_some_and(|r| r.is_recording())),
                permitted: Box::new(super::ax::is_trusted),
                own_pid,
            };
            (platform, hooks)
        }));
    }
    #[cfg(target_os = "windows")]
    {
        use crate::managers::audio::AudioRecordingManager;
        use std::sync::Arc;
        use tauri::Manager;
        let recorder = app
            .try_state::<Arc<AudioRecordingManager>>()
            .map(|s| s.inner().clone());
        let _ = FACTORY.set(Box::new(move || {
            let own_pid = std::process::id() as i64;
            let recorder = recorder.clone();
            let hooks = Hooks {
                completer: Arc::new(EngineCompleter),
                recording: Box::new(move || recorder.as_ref().is_some_and(|r| r.is_recording())),
                // Windows 没有「辅助功能」授权这一步；管理员窗口在读上下文时认出来（elevated）
                permitted: Box::new(|| true),
                own_pid,
            };
            (spext_assist_win::platform(), hooks)
        }));
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let _ = app;
    if let Some(s) = autocomplete::current_settings() {
        apply(&s);
    }
}

/// 设置变了：按总开关启停，开着时更新配置。
pub fn apply(s: &AutocompleteSettings) {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        let Ok(mut slot) = SLOT.lock() else {
            return;
        };
        if !s.enabled {
            if let Some(a) = slot.assist.take() {
                // 设置命令跑在主线程上；工作线程收尾时可能在等主线程（输入源、剪贴板），所以不在这里等它。
                // stop() 一开始就清掉 Gate（不再吞任何键），再拆拦截。
                std::thread::Builder::new()
                    .name("spext-assist-stop".into())
                    .spawn(move || a.stop())
                    .ok();
            }
            return;
        }
        let cfg = config_from(s);
        if let Some(a) = slot.assist.as_ref() {
            a.set_config(cfg);
            return;
        }
        let Some(factory) = FACTORY.get() else {
            return;
        };
        let (platform, hooks) = factory();
        let a = spext_core::autocomplete::assist::runner::start(platform, hooks, cfg);
        a.set_diagnostics(slot.diagnostics);
        slot.assist = Some(a);
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let _ = s;
}

// ---------------------------------------------------------------------------
// 命令（设置页）
// ---------------------------------------------------------------------------

/// 联想在别的应用里的运行状态。
#[derive(Serialize, Debug, Clone, Type)]
pub struct AssistState {
    /// 这个平台支持（macOS、Windows）
    pub supported: bool,
    /// 这个平台的实现是实验性的（Windows）
    pub experimental: bool,
    /// `macos` / `windows` / `other`
    pub platform: String,
    /// 有「辅助功能」权限（只查，不弹；Windows 没有这一步，恒为真）
    pub permitted: bool,
    /// `off` / `starting` / `no_permission` / `tap_failed` / `running` / `stopped` / `crashed`
    pub status: String,
    /// 出错的细节（`tap_failed` 时）
    pub detail: Option<String>,
    /// 记录下来的被接受的联想条数
    pub accepted_count: u32,
    /// 诊断开着
    pub diagnostics: bool,
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
fn status_code(s: &Status) -> (String, Option<String>) {
    let v = serde_json::to_value(s).unwrap_or_default();
    (
        v.get("state")
            .and_then(|x| x.as_str())
            .unwrap_or("stopped")
            .to_string(),
        v.get("detail").and_then(|x| x.as_str()).map(str::to_string),
    )
}

#[tauri::command]
#[specta::specta]
pub fn get_autocomplete_assist() -> AssistState {
    let (status, detail, diagnostics) = {
        let slot = SLOT.lock();
        let diagnostics = slot.as_ref().map(|s| s.diagnostics).unwrap_or(false);
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        let (status, detail) = slot
            .ok()
            .and_then(|s| s.assist.as_ref().map(|a| status_code(&a.status())))
            .unwrap_or(("off".into(), None));
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        let (status, detail) = {
            drop(slot);
            ("off".to_string(), None)
        };
        (status, detail, diagnostics)
    };
    AssistState {
        supported: SUPPORTED,
        experimental: EXPERIMENTAL,
        platform: PLATFORM.to_string(),
        permitted: permitted(),
        status,
        detail,
        accepted_count: super::lexicon::accepted_count(),
        diagnostics,
    }
}

fn permitted() -> bool {
    #[cfg(target_os = "macos")]
    {
        super::ax::is_trusted()
    }
    #[cfg(target_os = "windows")]
    {
        true
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        false
    }
}

/// 打开或关掉诊断。关掉时清空（诊断只在内存里，不写日志）。
#[tauri::command]
#[specta::specta]
pub fn set_autocomplete_diagnostics(on: bool) {
    if let Ok(mut slot) = SLOT.lock() {
        slot.diagnostics = on;
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        if let Some(a) = slot.assist.as_ref() {
            a.set_diagnostics(on);
        }
    }
}

/// 最近一次的诊断：JSON 文本（结构见 `spext_core::autocomplete::assist::control::Diagnostics`，
/// 前端的类型在 `src/spext/autocomplete/diagnostics.ts`）。没开或还没有时是 `null`。
#[tauri::command]
#[specta::specta]
pub fn get_autocomplete_diagnostics() -> Option<String> {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        let slot = SLOT.lock().ok()?;
        if !slot.diagnostics {
            return None;
        }
        let d = slot.assist.as_ref()?.diagnostics()?;
        serde_json::to_string(&d).ok()
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        None
    }
}

/// 打开系统设置的「辅助功能」页（用户在设置页点了按钮才调；不改任何系统设置）。
#[tauri::command]
#[specta::specta]
pub fn open_autocomplete_permission_settings() -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility")
            .spawn()
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
    #[cfg(not(target_os = "macos"))]
    {
        Err("unsupported".into())
    }
}

/// 清空记录下来的被接受的联想。返回删了几条。
#[tauri::command]
#[specta::specta]
pub fn clear_autocomplete_accepted() -> Result<u32, String> {
    autocomplete::clear_accepted()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_map_to_config() {
        let s = AutocompleteSettings {
            accept_key: "right_arrow".into(),
            word_key: "cmd_right".into(),
            pause_ms: 10,
            blocked_apps: vec![" com.example.a ".into(), "".into()],
            dev_apps: true,
            chrome_ax: true,
            ..Default::default()
        };
        let c = config_from(&s);
        assert_eq!(c.accept, Binding::RightArrow);
        assert_eq!(c.word, Binding::CmdRight);
        assert_eq!(c.pause_ms, control::MIN_PAUSE_MS);
        assert_eq!(c.apps.blocked, vec!["com.example.a".to_string()]);
        assert!(c.apps.dev_apps && c.chrome_ax && c.electron_ax);

        let d = config_from(&AutocompleteSettings::default());
        assert_eq!(d.accept, Binding::Tab);
        assert_eq!(d.word, Binding::AltRight);
        assert_eq!(d.pause_ms, control::DEFAULT_PAUSE_MS);
        assert!(!d.apps.dev_apps && !d.chrome_ax);
        assert_eq!(d.paste_when_cjk, !cfg!(target_os = "windows"));
    }

    #[test]
    fn bad_keys_fall_back() {
        assert_eq!(binding_from("nonsense", Binding::Tab), Binding::Tab);
        assert_eq!(binding_from("alt_right", Binding::Tab), Binding::AltRight);
        // 两个键一样：按词接受关掉；整段接受不能关
        let mut s = AutocompleteSettings {
            accept_key: "off".into(),
            word_key: "tab".into(),
            pause_ms: 99_999,
            blocked_apps: vec!["A".into(), "a".into(), " ".into(), "b".into()],
            ..Default::default()
        };
        sanitize(&mut s);
        assert_eq!(s.accept_key, "tab");
        assert_eq!(s.word_key, "off");
        assert_eq!(s.pause_ms as u64, control::MAX_PAUSE_MS);
        assert_eq!(s.blocked_apps, vec!["A".to_string(), "b".to_string()]);
    }

    #[test]
    fn diagnostics_are_off_by_default() {
        let st = get_autocomplete_assist();
        assert_eq!(
            st.supported,
            cfg!(any(target_os = "macos", target_os = "windows"))
        );
        assert_eq!(st.experimental, cfg!(target_os = "windows"));
        if cfg!(target_os = "windows") {
            assert!(st.permitted, "Windows has no accessibility permission step");
        }
        assert_eq!(st.status, "off");
        assert!(get_autocomplete_diagnostics().is_none());
    }
}
