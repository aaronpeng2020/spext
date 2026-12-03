//! 输入法：当前是不是会组字的中日韩输入法；候选窗有没有显示（`EVENT_OBJECT_IME_SHOW / HIDE`）。

use crate::keymap;
use spext_core::autocomplete::assist::InputSource;
use std::sync::atomic::{AtomicU32, Ordering};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::Input::Ime::ImmGetDefaultIMEWnd;
use windows::Win32::UI::Input::KeyboardAndMouse::GetKeyboardLayout;
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowThreadProcessId, SendMessageTimeoutW, EVENT_OBJECT_IME_CHANGE, EVENT_OBJECT_IME_HIDE,
    EVENT_OBJECT_IME_SHOW, SMTO_ABORTIFHUNG, WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS,
};

const WM_IME_CONTROL: u32 = 0x0283;
const IMC_GETCONVERSIONMODE: usize = 0x0001;
const IMC_GETOPENSTATUS: usize = 0x0005;

/// 问输入法窗口一个问题，50 毫秒内没回答就算不知道（目标应用卡住时不拖住我们）。
fn ime_query(ime: HWND, what: usize) -> Option<u32> {
    let mut result = 0usize;
    let ok = unsafe {
        SendMessageTimeoutW(
            ime,
            WM_IME_CONTROL,
            WPARAM(what),
            LPARAM(0),
            SMTO_ABORTIFHUNG,
            50,
            Some(&mut result),
        )
    };
    (ok.0 != 0).then_some(result as u32)
}

/// 前台（有焦点的窗口所在线程）的输入源。
pub fn input_source(focus: HWND, tid: u32) -> InputSource {
    let hkl = unsafe { GetKeyboardLayout(tid) };
    let langid = (hkl.0 as usize & 0xFFFF) as u16;
    let mut id = format!("{:08X}", hkl.0 as usize as u32);
    let cjk = if keymap::is_cjk_lang(langid) {
        let ime = unsafe { ImmGetDefaultIMEWnd(focus) };
        let (open, conv) = if ime.is_invalid() {
            (None, None)
        } else {
            (
                ime_query(ime, IMC_GETOPENSTATUS).map(|v| v != 0),
                ime_query(ime, IMC_GETCONVERSIONMODE),
            )
        };
        id.push_str(&format!(
            " open={} conv={}",
            open.map_or("?".to_string(), |o| o.to_string()),
            conv.map_or("?".to_string(), |c| format!("{c:#x}"))
        ));
        keymap::ime_composes(langid, open, conv)
    } else {
        false
    };
    InputSource { id, cjk }
}

/// 候选窗正在显示的进程号（0：没有）。`EVENT_OBJECT_IME_SHOW` 设、`IME_HIDE` 清。
static CANDIDATES_PID: AtomicU32 = AtomicU32::new(0);

/// 这个进程的输入法候选窗正在显示（= 正在组字）。
pub fn candidates_visible(pid: u32) -> bool {
    pid != 0 && CANDIDATES_PID.load(Ordering::SeqCst) == pid
}

unsafe extern "system" fn on_win_event(
    _hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    _obj: i32,
    _child: i32,
    _thread: u32,
    _time: u32,
) {
    let mut pid = 0u32;
    if !hwnd.is_invalid() {
        unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    }
    if event == EVENT_OBJECT_IME_SHOW {
        CANDIDATES_PID.store(pid.max(1), Ordering::SeqCst);
    } else if event == EVENT_OBJECT_IME_HIDE {
        CANDIDATES_PID.store(0, Ordering::SeqCst);
    }
}

/// 在当前线程（要有消息循环）上监听输入法候选窗的显示和隐藏。返回钩子，线程退出前 [`unwatch`]。
pub fn watch() -> Option<HWINEVENTHOOK> {
    let h = unsafe {
        SetWinEventHook(
            EVENT_OBJECT_IME_SHOW,
            EVENT_OBJECT_IME_CHANGE,
            None,
            Some(on_win_event),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        )
    };
    (!h.is_invalid()).then_some(h)
}

pub fn unwatch(h: HWINEVENTHOOK) {
    unsafe {
        let _ = UnhookWinEvent(h);
    }
    CANDIDATES_PID.store(0, Ordering::SeqCst);
}
