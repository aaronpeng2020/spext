//! 「粘贴原文」快捷键：把刚粘贴的校正结果换成未经 LLM 的规则层结果。
//!
//! Handy 没有现成的「重新粘贴上一条」：托盘里只有「复制上一条转录」（放进剪贴板，不粘贴），
//! 而且复制的是后处理后的文本。这里另做一个快捷键：
//!
//! 1. 每次粘贴成功后记下「粘贴了什么、它的原文是什么」（只记经过 LLM 且和原文不同的那次；
//!    之后任何一次粘贴都会覆盖它）。
//! 2. 按快捷键（松开时执行，免得按着的修饰键和退格拼成「⌥⌫ 删一个词」）：等修饰键都松开，
//!    按 [`spext_core::undo::plan`] 退格删掉和原文不同的那一截，再用 Handy 的粘贴流程粘贴原文剩下的部分。
//! 3. 只能用一次；离上次粘贴超过 [`MAX_AGE`] 不执行（光标多半已经挪走了）。
//!
//! 可靠程度（见 docs/m1.md 工作包 4）：前提是光标还停在刚粘贴的文字末尾、中间没打过别的字。
//! 普通输入框、文本编辑器、聊天软件、浏览器里一般可靠；终端能退格但粘贴可能被当成命令执行（开了
//! 自动发送的不执行撤销）；带自动补全或自动格式化的编辑器（代码编辑器补了括号、Markdown 编辑器
//! 改了格式）里实际文字和粘贴的不同，会删错。

use crate::actions::ShortcutAction;
use crate::settings::{get_settings, PasteMethod, ShortcutBinding};
use enigo::{Direction, Key, Keyboard};
use log::{debug, info, warn};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};

/// 快捷键的 binding id。
pub const BINDING_ID: &str = "spext_paste_original";

/// 超过这么久不撤销。
pub const MAX_AGE: Duration = Duration::from_secs(120);

/// 默认快捷键。macOS：⌥⇧Z（⌥Z 平时打出 Ω、⌥⇧Z 打出 ¸，几乎没人用）；
/// Windows / Linux：Ctrl+Alt+Shift+Z（Ctrl+Alt+Z 是 QQ 的「提取消息」，Ctrl+Shift+Z 是很多软件的「重做」）。
#[cfg(target_os = "macos")]
pub const DEFAULT_SHORTCUT: &str = "option+shift+z";
#[cfg(not(target_os = "macos"))]
pub const DEFAULT_SHORTCUT: &str = "ctrl+alt+shift+z";

/// Handy 的 `get_default_settings` 里调用：默认快捷键表加上这一个。已有设置的用户读设置时
/// Handy 会把缺的默认快捷键补进去，所以升级的用户也有。
pub fn add_default_binding(bindings: &mut HashMap<String, ShortcutBinding>) {
    bindings.insert(
        BINDING_ID.to_string(),
        ShortcutBinding {
            id: BINDING_ID.to_string(),
            name: "Paste Original".to_string(),
            description: "Replaces the last corrected text with the text before LLM correction."
                .to_string(),
            default_binding: DEFAULT_SHORTCUT.to_string(),
            current_binding: DEFAULT_SHORTCUT.to_string(),
        },
    );
    super::fix::add_default_binding(bindings);
    super::translate_text::add_default_binding(bindings);
}

/// 作废记录（「修正上一句」在原处换掉了文字之后）。
pub fn forget() {
    *last() = None;
}

struct LastPaste {
    pasted: String,
    original: String,
    trailing_space: bool,
    at: Instant,
}

static LAST: Mutex<Option<LastPaste>> = Mutex::new(None);

fn last() -> std::sync::MutexGuard<'static, Option<LastPaste>> {
    LAST.lock().unwrap_or_else(|e| e.into_inner())
}

/// 粘贴成功后调用（Handy 的粘贴线程里）。`original` 是没经过 LLM 的文本；和 `pasted` 一样时清掉记录。
pub fn remember(app: &AppHandle, pasted: &str, original: &str) {
    // 「修正上一句」（工作包 2）也要知道刚粘贴了什么，从这个已有的调用点转过去
    super::fix::remember(app, pasted);
    let mut slot = last();
    if pasted == original {
        *slot = None;
        return;
    }
    *slot = Some(LastPaste {
        pasted: pasted.to_string(),
        original: original.to_string(),
        trailing_space: get_settings(app).append_trailing_space,
        at: Instant::now(),
    });
}

/// 为什么不执行撤销。
#[derive(Debug, PartialEq, Eq)]
enum Skip {
    Nothing,
    TooOld,
    AutoSubmitted,
    NoKeystrokes,
}

fn take_plan(
    auto_submit: bool,
    paste_method: PasteMethod,
) -> Result<(spext_core::undo::UndoPlan, String), Skip> {
    let entry = last().take().ok_or(Skip::Nothing)?;
    if entry.at.elapsed() > MAX_AGE {
        return Err(Skip::TooOld);
    }
    if auto_submit {
        return Err(Skip::AutoSubmitted);
    }
    if matches!(
        paste_method,
        PasteMethod::None | PasteMethod::ExternalScript
    ) {
        return Err(Skip::NoKeystrokes);
    }
    spext_core::undo::plan(&entry.pasted, &entry.original, entry.trailing_space)
        .map(|plan| (plan, entry.original))
        .ok_or(Skip::Nothing)
}

/// 修饰键是否都松开了。
#[cfg(target_os = "macos")]
fn modifiers_released() -> bool {
    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGEventSourceFlagsState(state_id: i32) -> u64;
    }
    const HID_SYSTEM_STATE: i32 = 1;
    // shift、control、option、command
    const MASK: u64 = 0x0002_0000 | 0x0004_0000 | 0x0008_0000 | 0x0010_0000;
    // SAFETY: 只读系统的修饰键状态，没有指针参数
    unsafe { CGEventSourceFlagsState(HID_SYSTEM_STATE) & MASK == 0 }
}

#[cfg(target_os = "windows")]
fn modifiers_released() -> bool {
    #[link(name = "user32")]
    extern "system" {
        fn GetAsyncKeyState(vkey: i32) -> i16;
    }
    // shift、ctrl、alt、左右 win
    [0x10, 0x11, 0x12, 0x5B, 0x5C]
        .iter()
        // SAFETY: 只读按键状态
        .all(|&vk| unsafe { GetAsyncKeyState(vk) } >= 0)
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn modifiers_released() -> bool {
    true
}

pub(super) fn wait_for_modifiers() {
    let deadline = Instant::now() + Duration::from_secs(2);
    while !modifiers_released() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    // 留一点时间给前台应用处理松键
    std::thread::sleep(Duration::from_millis(60));
}

/// 在主线程上用 Handy 共用的 Enigo 按退格（和 Handy 的粘贴一样，macOS 要求在主线程）。
pub(super) fn press_backspaces(app: &AppHandle, count: usize) -> Result<(), String> {
    // 一批按太多，有的应用（Electron）会丢键；分批、中间歇一下
    const BATCH: usize = 8;
    let mut left = count;
    while left > 0 {
        let n = left.min(BATCH);
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        let handle = app.clone();
        app.run_on_main_thread(move || {
            let result = (|| {
                let state = handle
                    .try_state::<crate::input::EnigoState>()
                    .ok_or("Enigo state not initialized")?;
                let mut enigo = state.0.lock().map_err(|e| e.to_string())?;
                for _ in 0..n {
                    enigo
                        .key(Key::Backspace, Direction::Click)
                        .map_err(|e| format!("Failed to press Backspace: {e}"))?;
                }
                Ok::<(), String>(())
            })();
            let _ = tx.send(result);
        })
        .map_err(|e| format!("Failed to run input on the main thread: {e}"))?;
        rx.recv()
            .map_err(|_| "Main thread dropped the input request".to_string())??;
        left -= n;
        std::thread::sleep(Duration::from_millis(15));
    }
    Ok(())
}

fn paste_original(app: &AppHandle) {
    let settings = get_settings(app);
    let (plan, original) = match take_plan(settings.auto_submit, settings.paste_method) {
        Ok(p) => p,
        Err(skip) => {
            info!("Paste original: nothing done ({skip:?})");
            return;
        }
    };
    wait_for_modifiers();
    debug!(
        "Paste original: {} backspaces, then paste {} chars",
        plan.backspaces,
        plan.insert.as_ref().map_or(0, |s| s.chars().count())
    );
    if let Err(e) = press_backspaces(app, plan.backspaces) {
        warn!("Paste original: {e}");
        return;
    }
    if let Some(text) = plan.insert {
        std::thread::sleep(Duration::from_millis(30));
        if let Err(e) = crate::utils::paste(text, app.clone()) {
            warn!("Paste original: paste failed: {e}");
            return;
        }
    }
    // 用户不要 LLM 改的：记进历史，也是一次改正（工作包 2）
    super::fix::after_paste_original(app, &original);
}

struct PasteOriginalAction;

impl ShortcutAction for PasteOriginalAction {
    fn start(&self, _app: &AppHandle, _binding_id: &str, _shortcut_str: &str) {}

    fn stop(&self, app: &AppHandle, _binding_id: &str, _shortcut_str: &str) {
        let app = app.clone();
        // 不占快捷键的回调线程：要等修饰键松开、要在主线程按键
        if let Err(e) = std::thread::Builder::new()
            .name("spext-paste-original".into())
            .spawn(move || paste_original(&app))
        {
            warn!("Failed to start paste original: {e}");
        }
    }
}

/// Handy 的 `ACTION_MAP` 里调用：加上这个快捷键的动作。
pub fn register(map: &mut HashMap<String, Arc<dyn ShortcutAction>>) {
    map.insert(
        BINDING_ID.to_string(),
        Arc::new(PasteOriginalAction) as Arc<dyn ShortcutAction>,
    );
    super::fix::register(map);
    super::translate_text::register(map);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(pasted: &str, original: &str, age: Duration) {
        *last() = Some(LastPaste {
            pasted: pasted.into(),
            original: original.into(),
            trailing_space: false,
            at: Instant::now() - age,
        });
    }

    // LAST 是全局的，几种情况放在一个测试里按顺序跑
    #[test]
    fn plans_once_and_refuses_when_unsafe() {
        set("后天开会。", "明天，不对，后天开会", Duration::ZERO);
        let (plan, _) = take_plan(false, PasteMethod::CtrlV).unwrap();
        assert_eq!(plan.backspaces, 5);
        assert_eq!(plan.insert.as_deref(), Some("明天，不对，后天开会"));
        // 只能用一次
        assert_eq!(take_plan(false, PasteMethod::CtrlV), Err(Skip::Nothing));

        set(
            "后天开会。",
            "明天，不对，后天开会",
            MAX_AGE + Duration::from_secs(1),
        );
        assert_eq!(take_plan(false, PasteMethod::CtrlV), Err(Skip::TooOld));

        set("后天开会。", "明天，不对，后天开会", Duration::ZERO);
        assert_eq!(
            take_plan(true, PasteMethod::CtrlV),
            Err(Skip::AutoSubmitted)
        );

        set("后天开会。", "明天，不对，后天开会", Duration::ZERO);
        assert_eq!(take_plan(false, PasteMethod::None), Err(Skip::NoKeystrokes));
        assert_eq!(take_plan(false, PasteMethod::CtrlV), Err(Skip::Nothing));
    }

    #[test]
    fn default_shortcut_is_valid_for_both_keyboard_implementations() {
        use crate::shortcut::{handy_keys, tauri_impl};
        assert_eq!(tauri_impl::validate_shortcut(DEFAULT_SHORTCUT), Ok(()));
        assert_eq!(handy_keys::validate_shortcut(DEFAULT_SHORTCUT), Ok(()));
        let mut bindings = HashMap::new();
        add_default_binding(&mut bindings);
        assert_eq!(bindings[BINDING_ID].current_binding, DEFAULT_SHORTCUT);
    }
}
