//! 「修正上一句」快捷键（M2 工作包 2，设计见 docs/m2.md「采集改正：两个入口」）。
//!
//! 1. 每次粘贴成功后记下粘贴的文本、对应的历史条目、时间、前台应用（[`remember`]，由「粘贴原文」已有的
//!    调用点 `spext::undo::remember` 转过来，不加新的上游调用点）。
//! 2. 按快捷键：先判断能不能在原处替换（[`precheck`]，macOS 再用辅助功能接口看光标前面是不是正好是刚粘贴的
//!    文本、前台应用是不是粘贴时那个），然后弹出小编辑框（macOS 是不抢前台的浮动面板，Windows 是置顶小窗）。
//! 3. 确认后：改后的文本记进历史并学习；能替换的，编辑框关掉、焦点回到目标应用后**再检查一次**，
//!    像「粘贴原文」那样退格删掉不同的那一截再粘贴；不能替换或第二次检查没过，只把改后的文字放进剪贴板
//!    并提示（宁可不换，也不删错用户的内容）。
//!
//! Windows、Linux 上读不了输入框（UI Automation 没做，本机也验证不了），一律只放剪贴板。

use crate::actions::ShortcutAction;
use crate::notices::{self, Notice, NoticeCode, NoticeSource};
use crate::settings::{get_settings, PasteMethod, ShortcutBinding};
use log::{debug, info, warn};
use serde::Serialize;
use specta::Type;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_clipboard_manager::ClipboardExt;

/// 快捷键的 binding id。
pub const BINDING_ID: &str = "spext_fix_last";

/// 编辑框窗口的 label（`capabilities/default.json` 里也要有）。
pub const WINDOW_LABEL: &str = "spext_fix";

/// 离上次粘贴超过这么久，不在原处替换（光标多半已经挪走了），只放剪贴板。
pub const MAX_AGE: Duration = Duration::from_secs(120);

/// 默认快捷键。macOS ⌥⇧E（⌥E 是输入重音符的死键，⌥⇧E 打出 ´，几乎没人用）；
/// Windows / Linux：Ctrl+Alt+Shift+E（Ctrl+Alt+E 在欧洲键盘上是 AltGr+E = €）。
#[cfg(target_os = "macos")]
pub const DEFAULT_SHORTCUT: &str = "option+shift+e";
#[cfg(not(target_os = "macos"))]
pub const DEFAULT_SHORTCUT: &str = "ctrl+alt+shift+e";

const WINDOW_WIDTH: f64 = 560.0;
const WINDOW_HEIGHT: f64 = 176.0;

/// `spext::undo::add_default_binding` 里调用：默认快捷键表加上这一个。
pub fn add_default_binding(bindings: &mut HashMap<String, ShortcutBinding>) {
    bindings.insert(
        BINDING_ID.to_string(),
        ShortcutBinding {
            id: BINDING_ID.to_string(),
            name: "Fix Last Dictation".to_string(),
            description:
                "Opens the last dictated text for editing and replaces it where it was pasted."
                    .to_string(),
            default_binding: DEFAULT_SHORTCUT.to_string(),
            current_binding: DEFAULT_SHORTCUT.to_string(),
        },
    );
}

// ---------------------------------------------------------------------------
// 记下上一句
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct Last {
    pasted: String,
    file_name: Option<String>,
    trailing_space: bool,
    at: Instant,
    /// 粘贴时的前台应用（macOS 进程号）
    pid: Option<i32>,
}

static LAST: Mutex<Option<Last>> = Mutex::new(None);
/// 保存历史时记下的录音文件名，粘贴成功后和粘贴的文本对上
static PENDING_ENTRY: Mutex<Option<(String, Instant)>> = Mutex::new(None);

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// 保存一条历史前调用（`spext::history::record`）。
pub fn note_entry(file_name: &str) {
    *lock(&PENDING_ENTRY) = Some((file_name.to_string(), Instant::now()));
}

/// 粘贴成功后调用（`spext::undo::remember`，Handy 的粘贴线程里）。
pub fn remember(app: &AppHandle, pasted: &str) {
    let file_name = lock(&PENDING_ENTRY)
        .take()
        .filter(|(_, at)| at.elapsed() < Duration::from_secs(30))
        .map(|(f, _)| f);
    #[cfg(target_os = "macos")]
    let pid = super::ax::frontmost_pid();
    #[cfg(not(target_os = "macos"))]
    let pid = None;
    *lock(&LAST) = Some(Last {
        pasted: pasted.to_string(),
        file_name,
        trailing_space: get_settings(app).append_trailing_space,
        at: Instant::now(),
        pid,
    });
}

// ---------------------------------------------------------------------------
// 能不能在原处替换
// ---------------------------------------------------------------------------

/// 为什么不在原处替换（只放剪贴板）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum NoReplace {
    /// 最近没有粘贴过（编辑的是历史里最近一条）
    NoRecentPaste,
    /// 离上次粘贴太久
    TooOld,
    /// 开了「自动发送」：文字多半已经发出去了
    AutoSubmit,
    /// 粘贴方式是「不粘贴」或外部脚本
    NoKeystrokes,
    /// 这个系统上读不了输入框（Windows、Linux）
    Unsupported,
    /// 读不到前台输入框的内容
    Unreadable,
    /// 前台已经换了应用
    OtherApp,
    /// 光标前面不再是刚粘贴的文字（挪了光标、又打了字、应用改了格式、或已经发送）
    TextChanged,
}

impl NoReplace {
    fn code(self) -> &'static str {
        match self {
            Self::NoRecentPaste => "no_recent_paste",
            Self::TooOld => "too_old",
            Self::AutoSubmit => "auto_submit",
            Self::NoKeystrokes => "no_keystrokes",
            Self::Unsupported => "unsupported",
            Self::Unreadable => "unreadable",
            Self::OtherApp => "other_app",
            Self::TextChanged => "text_changed",
        }
    }
}

/// 不看前台应用就能判断的条件。
fn precheck(age: Duration, auto_submit: bool, method: PasteMethod) -> Result<(), NoReplace> {
    if age > MAX_AGE {
        return Err(NoReplace::TooOld);
    }
    if auto_submit {
        return Err(NoReplace::AutoSubmit);
    }
    if matches!(method, PasteMethod::None | PasteMethod::ExternalScript) {
        return Err(NoReplace::NoKeystrokes);
    }
    Ok(())
}

/// 光标前面的文字是不是正好以刚粘贴的文本结尾。
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn caret_follows(
    before_caret: Option<&str>,
    pasted: &str,
    trailing_space: bool,
) -> Result<(), NoReplace> {
    let before = before_caret.ok_or(NoReplace::Unreadable)?;
    let norm = |s: &str| s.replace("\r\n", "\n").replace('\r', "\n");
    let mut want = norm(pasted);
    if trailing_space {
        want.push(' ');
    }
    if want.trim().is_empty() || !norm(before).ends_with(&want) {
        return Err(NoReplace::TextChanged);
    }
    Ok(())
}

/// 看前台应用：是不是粘贴时那个、光标前面是不是刚粘贴的文本。
#[cfg(target_os = "macos")]
fn target_check(pid: Option<i32>, pasted: &str, trailing_space: bool) -> Result<(), NoReplace> {
    let focus = super::ax::focused().ok_or(NoReplace::Unreadable)?;
    if pid.is_some_and(|p| p != focus.pid) {
        return Err(NoReplace::OtherApp);
    }
    caret_follows(focus.before_caret.as_deref(), pasted, trailing_space)
}

#[cfg(not(target_os = "macos"))]
fn target_check(_pid: Option<i32>, _pasted: &str, _trailing_space: bool) -> Result<(), NoReplace> {
    Err(NoReplace::Unsupported)
}

// ---------------------------------------------------------------------------
// 一次修正
// ---------------------------------------------------------------------------

struct Session {
    pasted: String,
    file_name: Option<String>,
    trailing_space: bool,
    pid: Option<i32>,
    verdict: Result<(), NoReplace>,
    /// Windows：打开编辑框前的前台窗口，关掉后切回去
    #[cfg(target_os = "windows")]
    foreground: isize,
}

static SESSION: Mutex<Option<Session>> = Mutex::new(None);

/// 编辑框里显示的。
#[derive(Serialize, Debug, Clone, Type)]
pub struct FixLastView {
    pub text: String,
    /// 确认后会在原处替换（否则只放剪贴板）
    pub can_replace: bool,
    /// 不能替换的原因（`NoReplace` 的代码）
    pub reason: Option<String>,
}

fn view(s: &Session) -> FixLastView {
    FixLastView {
        text: s.pasted.clone(),
        can_replace: s.verdict.is_ok(),
        reason: s.verdict.err().map(|r| r.code().to_string()),
    }
}

/// 最近没粘贴过时，编辑历史里最近一条（显示改后 > 输出）。
fn latest_entry(app: &AppHandle) -> Option<(String, String)> {
    let conn = super::history::open(app)?;
    conn.query_row(
        "SELECT h.file_name, COALESCE(e.edited_text, NULLIF(h.post_processed_text, ''), h.transcription_text)
         FROM transcription_history h
         LEFT JOIN spext_entry_edits e ON e.file_name = h.file_name AND e.deleted = 0
         WHERE h.source_name IS NULL AND h.transcription_text != ''
         ORDER BY h.id DESC LIMIT 1",
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .ok()
}

fn open(app: &AppHandle) {
    let settings = get_settings(app);
    let last = lock(&LAST).clone();
    #[cfg(target_os = "windows")]
    let foreground = win::foreground();
    let session = match last {
        Some(l) => {
            let verdict = precheck(l.at.elapsed(), settings.auto_submit, settings.paste_method)
                .and_then(|_| target_check(l.pid, &l.pasted, l.trailing_space));
            Session {
                pasted: l.pasted,
                file_name: l.file_name,
                trailing_space: l.trailing_space,
                pid: l.pid,
                verdict,
                #[cfg(target_os = "windows")]
                foreground,
            }
        }
        None => {
            let Some((file_name, text)) = latest_entry(app) else {
                info!("Fix last: nothing to fix");
                return;
            };
            Session {
                pasted: text,
                file_name: Some(file_name),
                trailing_space: false,
                pid: None,
                verdict: Err(NoReplace::NoRecentPaste),
                #[cfg(target_os = "windows")]
                foreground,
            }
        }
    };
    debug!("Fix last: opening (replace: {:?})", session.verdict);
    let v = view(&session);
    *lock(&SESSION) = Some(session);
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        show_window(&handle);
        let _ = handle.emit_to(WINDOW_LABEL, "spext-fix-open", v);
    });
}

/// 编辑框打开时取要显示的内容（事件可能比页面先到）。
#[tauri::command]
#[specta::specta]
pub fn get_fix_last() -> Option<FixLastView> {
    lock(&SESSION).as_ref().map(view)
}

/// 取消：关掉编辑框，什么都不做。
#[tauri::command]
#[specta::specta]
pub fn cancel_fix_last(app: AppHandle) {
    if lock(&SESSION).take().is_some() {
        close_window(&app, None);
    }
}

/// 确认：记进历史并学习，然后在原处替换或放进剪贴板。
#[tauri::command]
#[specta::specta]
pub fn submit_fix_last(app: AppHandle, text: String) -> Result<(), String> {
    let Some(s) = lock(&SESSION).take() else {
        return Ok(());
    };
    #[cfg(target_os = "windows")]
    let fg = Some(s.foreground);
    #[cfg(not(target_os = "windows"))]
    let fg = None;
    close_window(&app, fg);
    let text = text.trim_end_matches(['\n', '\r']).to_string();
    if text.trim().is_empty() || text == s.pasted {
        return Ok(());
    }
    // 历史和学习
    if let Some(file) = &s.file_name {
        record(&app, file, &text, super::entries::SOURCE_FIX_LAST);
    }
    std::thread::Builder::new()
        .name("spext-fix-last".into())
        .spawn(move || replace_or_copy(&app, s, text))
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// 把改后的文本记进这条历史并学习，通知历史页更新。
fn record(app: &AppHandle, file_name: &str, text: &str, source: &str) {
    let Some(conn) = super::history::open(app) else {
        return;
    };
    match super::entries::texts_by_file(&conn, file_name) {
        Ok(Some(texts)) => match super::entries::save_edit(app, &conn, &texts, text, source) {
            Ok(_) => {
                let _ = app.emit(
                    "spext-history-edited",
                    serde_json::json!({ "file_name": file_name }),
                );
            }
            Err(e) => warn!("Fix last: saving the edit failed: {e}"),
        },
        Ok(None) => debug!("Fix last: the entry is gone"),
        Err(e) => warn!("Fix last: {e}"),
    }
}

fn replace_or_copy(app: &AppHandle, s: Session, text: String) {
    // 等编辑框关掉、焦点回到目标应用
    std::thread::sleep(Duration::from_millis(200));
    let verdict = s
        .verdict
        .and_then(|_| target_check(s.pid, &s.pasted, s.trailing_space));
    match verdict {
        Ok(()) => {
            let Some(plan) = spext_core::undo::plan(&s.pasted, &text, s.trailing_space) else {
                return;
            };
            super::undo::wait_for_modifiers();
            debug!(
                "Fix last: {} backspaces, then paste {} chars",
                plan.backspaces,
                plan.insert.as_ref().map_or(0, |t| t.chars().count())
            );
            if let Err(e) = super::undo::press_backspaces(app, plan.backspaces) {
                warn!("Fix last: {e}");
                copy(app, &text, NoReplace::TextChanged);
                return;
            }
            if let Some(insert) = plan.insert {
                std::thread::sleep(Duration::from_millis(30));
                if let Err(e) = crate::utils::paste(insert, app.clone()) {
                    warn!("Fix last: paste failed: {e}");
                    copy(app, &text, NoReplace::TextChanged);
                    return;
                }
            }
            // 「粘贴原文」记的是换之前的那句，作废；再按一次「修正上一句」改的是这次的结果
            super::undo::forget();
            if let Some(l) = lock(&LAST).as_mut() {
                l.pasted = text;
                l.at = Instant::now();
            }
            info!("Fix last: replaced in place");
        }
        Err(reason) => copy(app, &text, reason),
    }
}

fn copy(app: &AppHandle, text: &str, reason: NoReplace) {
    info!("Fix last: copied instead of replacing ({})", reason.code());
    if let Err(e) = app.clipboard().write_text(text) {
        warn!("Fix last: clipboard: {e}");
    }
    notices::raise(
        app,
        Notice::new(NoticeCode::FixLastCopied, NoticeSource::Dictation)
            .with_detail(Some(reason.code().to_string())),
    );
}

/// 「粘贴原文」用过之后调用（`spext::undo`）：用户把 LLM 的结果换回了原文，也是一次改正。
pub fn after_paste_original(app: &AppHandle, original: &str) {
    let last = lock(&LAST).clone();
    let Some(l) = last else {
        return;
    };
    if let Some(file) = &l.file_name {
        record(app, file, original, super::entries::SOURCE_PASTE_ORIGINAL);
    }
    if let Some(slot) = lock(&LAST).as_mut() {
        slot.pasted = original.to_string();
    }
}

// ---------------------------------------------------------------------------
// 编辑框窗口
// ---------------------------------------------------------------------------

/// 放在鼠标所在屏幕的上三分之一处（逻辑坐标）。
fn window_position(app: &AppHandle) -> Option<(f64, f64)> {
    let monitors = app.available_monitors().ok()?;
    let cursor = crate::input::get_cursor_position(app);
    let pick = monitors.iter().find(|m| {
        let Some((cx, cy)) = cursor else { return false };
        let scale = if cfg!(target_os = "windows") {
            1.0
        } else {
            m.scale_factor()
        };
        let (x, y) = (m.position().x as f64 / scale, m.position().y as f64 / scale);
        let (w, h) = (
            m.size().width as f64 / scale,
            m.size().height as f64 / scale,
        );
        (cx as f64) >= x && (cx as f64) < x + w && (cy as f64) >= y && (cy as f64) < y + h
    });
    let m = pick.or_else(|| monitors.first())?;
    let scale = m.scale_factor();
    let (x, y) = (m.position().x as f64 / scale, m.position().y as f64 / scale);
    let (w, h) = (
        m.size().width as f64 / scale,
        m.size().height as f64 / scale,
    );
    Some((x + (w - WINDOW_WIDTH) / 2.0, y + h / 4.0))
}

#[cfg(target_os = "macos")]
tauri_nspanel::tauri_panel! {
    panel!(FixLastPanel {
        config: {
            can_become_key_window: true,
            is_floating_panel: true
        }
    })
}

#[cfg(target_os = "macos")]
fn show_window(app: &AppHandle) {
    use tauri_nspanel::{CollectionBehavior, ManagerExt, PanelBuilder, PanelLevel, StyleMask};
    let pos = window_position(app);
    if let Ok(panel) = app.get_webview_panel(WINDOW_LABEL) {
        if let (Some((x, y)), Some(w)) = (pos, app.get_webview_window(WINDOW_LABEL)) {
            let _ = w.set_position(tauri::Position::Logical(tauri::LogicalPosition { x, y }));
        }
        panel.show_and_make_key();
        return;
    }
    let (x, y) = pos.unwrap_or((200.0, 200.0));
    // 不抢前台的面板（和 Spotlight 一样）：能打字，但目标应用一直是前台，关掉后焦点回到它的输入框
    match PanelBuilder::<_, FixLastPanel>::new(app, WINDOW_LABEL)
        .url(tauri::WebviewUrl::App("src/spext/fix/index.html".into()))
        .title("SPEXT")
        .position(tauri::Position::Logical(tauri::LogicalPosition { x, y }))
        .size(tauri::Size::Logical(tauri::LogicalSize {
            width: WINDOW_WIDTH,
            height: WINDOW_HEIGHT,
        }))
        .level(PanelLevel::ModalPanel)
        .has_shadow(true)
        .transparent(true)
        .corner_radius(12.0)
        .style_mask(StyleMask::empty().borderless().nonactivating_panel())
        .with_window(|w| w.decorations(false).transparent(true))
        .collection_behavior(
            CollectionBehavior::new()
                .can_join_all_spaces()
                .full_screen_auxiliary(),
        )
        .build()
    {
        Ok(panel) => panel.show_and_make_key(),
        Err(e) => warn!("Fix last: failed to create the panel: {e}"),
    }
}

#[cfg(not(target_os = "macos"))]
fn show_window(app: &AppHandle) {
    let pos = window_position(app);
    let w = match app.get_webview_window(WINDOW_LABEL) {
        Some(w) => w,
        None => {
            let (x, y) = pos.unwrap_or((200.0, 200.0));
            match tauri::WebviewWindowBuilder::new(
                app,
                WINDOW_LABEL,
                tauri::WebviewUrl::App("src/spext/fix/index.html".into()),
            )
            .title("SPEXT")
            .inner_size(WINDOW_WIDTH, WINDOW_HEIGHT)
            .position(x, y)
            .decorations(false)
            .transparent(true)
            .always_on_top(true)
            .skip_taskbar(true)
            .resizable(false)
            .focused(true)
            .visible(false)
            .build()
            {
                Ok(w) => w,
                Err(e) => {
                    warn!("Fix last: failed to create the window: {e}");
                    return;
                }
            }
        }
    };
    if let Some((x, y)) = pos {
        let _ = w.set_position(tauri::Position::Logical(tauri::LogicalPosition { x, y }));
    }
    let _ = w.show();
    let _ = w.set_focus();
}

fn close_window(app: &AppHandle, _foreground: Option<isize>) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        #[cfg(target_os = "macos")]
        {
            use tauri_nspanel::ManagerExt;
            if let Ok(panel) = handle.get_webview_panel(WINDOW_LABEL) {
                panel.hide();
            }
        }
        #[cfg(not(target_os = "macos"))]
        if let Some(w) = handle.get_webview_window(WINDOW_LABEL) {
            let _ = w.hide();
        }
        #[cfg(target_os = "windows")]
        if let Some(hwnd) = _foreground {
            win::restore(hwnd);
        }
    });
}

#[cfg(target_os = "windows")]
mod win {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, SetForegroundWindow};

    pub fn foreground() -> isize {
        // SAFETY: 只读当前前台窗口的句柄
        unsafe { GetForegroundWindow() }.0 as isize
    }

    pub fn restore(hwnd: isize) {
        if hwnd != 0 {
            // SAFETY: 句柄可能已经失效，SetForegroundWindow 对失效句柄只是返回失败
            let _ = unsafe { SetForegroundWindow(HWND(hwnd as *mut core::ffi::c_void)) };
        }
    }
}

// ---------------------------------------------------------------------------
// 快捷键
// ---------------------------------------------------------------------------

struct FixLastAction;

impl ShortcutAction for FixLastAction {
    fn start(&self, _app: &AppHandle, _binding_id: &str, _shortcut_str: &str) {}

    fn stop(&self, app: &AppHandle, _binding_id: &str, _shortcut_str: &str) {
        let app = app.clone();
        // 辅助功能查询可能要等一下，不占快捷键的回调线程
        if let Err(e) = std::thread::Builder::new()
            .name("spext-fix-open".into())
            .spawn(move || open(&app))
        {
            warn!("Failed to start fix last: {e}");
        }
    }
}

/// `spext::undo::register` 里调用：加上这个快捷键的动作。
pub fn register(map: &mut HashMap<String, Arc<dyn ShortcutAction>>) {
    map.insert(
        BINDING_ID.to_string(),
        Arc::new(FixLastAction) as Arc<dyn ShortcutAction>,
    );
}

/// 托盘标题（中文界面用中文），文字在 SPEXT 自己这里，不改上游翻译文件。
pub fn tray_title(strings: &crate::tray_i18n::TrayStrings) -> &'static str {
    let chinese = ["zh", "zh-TW"].into_iter().any(|locale| {
        crate::tray_i18n::get_tray_translations(Some(locale.to_string())).transcription_failed_title
            == strings.transcription_failed_title
    });
    if chinese {
        "改后的文字已复制"
    } else {
        "Edited Text Copied"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replaces_only_when_everything_lines_up() {
        let ok = Duration::from_secs(5);
        assert_eq!(precheck(ok, false, PasteMethod::CtrlV), Ok(()));
        assert_eq!(
            precheck(MAX_AGE + Duration::from_secs(1), false, PasteMethod::CtrlV),
            Err(NoReplace::TooOld)
        );
        assert_eq!(
            precheck(ok, true, PasteMethod::CtrlV),
            Err(NoReplace::AutoSubmit)
        );
        assert_eq!(
            precheck(ok, false, PasteMethod::None),
            Err(NoReplace::NoKeystrokes)
        );

        // 光标前面正好是刚粘贴的文字
        assert_eq!(
            caret_follows(Some("你好。把这个会画存一下"), "把这个会画存一下", false),
            Ok(())
        );
        assert_eq!(
            caret_follows(Some("把这个会画存一下 "), "把这个会画存一下", true),
            Ok(())
        );
        // 读不到
        assert_eq!(caret_follows(None, "x", false), Err(NoReplace::Unreadable));
        // 又打了字、挪了光标、发送了
        for before in ["把这个会画存一下吧", "把这个会画", "", "把这个会画存一下\n"]
        {
            assert_eq!(
                caret_follows(Some(before), "把这个会画存一下", false),
                Err(NoReplace::TextChanged),
                "{before:?}"
            );
        }
        // 应用把换行改成了 \r\n：照样认
        assert_eq!(
            caret_follows(Some("第一行\r\n第二行"), "第一行\n第二行", false),
            Ok(())
        );
        // 粘贴的是空白：不替换
        assert_eq!(
            caret_follows(Some("  "), " ", false),
            Err(NoReplace::TextChanged)
        );
    }

    #[test]
    fn default_shortcut_is_valid_for_both_keyboard_implementations() {
        use crate::shortcut::{handy_keys, tauri_impl};
        assert_eq!(tauri_impl::validate_shortcut(DEFAULT_SHORTCUT), Ok(()));
        assert_eq!(handy_keys::validate_shortcut(DEFAULT_SHORTCUT), Ok(()));
        assert_ne!(DEFAULT_SHORTCUT, super::super::undo::DEFAULT_SHORTCUT);
    }

    #[test]
    fn the_entry_is_matched_to_the_paste() {
        note_entry("handy-1.wav");
        assert_eq!(
            lock(&PENDING_ENTRY).as_ref().map(|e| e.0.as_str()),
            Some("handy-1.wav")
        );
    }
}
