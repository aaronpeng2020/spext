//! 桌面测试和兼容表探测用的小工具（`tests/desktop.rs`、`examples/compat.rs`）：启动应用、找窗口、拉到前台、
//! 像用户一样按键、按进程号结束。不是应用的一部分。

use std::process::{Child, Command};
use std::time::{Duration, Instant};
use windows::core::BOOL;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    MapVirtualKeyW, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS,
    KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, MAPVK_VK_TO_VSC, VIRTUAL_KEY,
};
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, EnumChildWindows, EnumWindows, GetClassNameW, GetForegroundWindow,
    GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId, IsWindowVisible,
    SendMessageTimeoutW, SetForegroundWindow, ShowWindow, SMTO_ABORTIFHUNG, SW_RESTORE, WM_GETTEXT,
    WM_GETTEXTLENGTH,
};

pub fn wait_until(ms: u64, mut f: impl FnMut() -> bool) -> bool {
    let t = Instant::now();
    while t.elapsed() < Duration::from_millis(ms) {
        if f() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    f()
}

/// 自己启动的进程：drop 时按进程号连子进程一起结束（`taskkill /PID … /T /F`）。
pub struct Launched {
    pub child: Child,
    pub pid: u32,
}

impl Launched {
    pub fn spawn(cmd: &mut Command) -> std::io::Result<Launched> {
        let child = cmd.spawn()?;
        let pid = child.id();
        Ok(Launched { child, pid })
    }
}

impl Drop for Launched {
    fn drop(&mut self) {
        let _ = Command::new("taskkill")
            .args(["/PID", &self.pid.to_string(), "/T", "/F"])
            .output();
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

struct Find {
    pid: Option<u32>,
    class: Option<Vec<u16>>,
    found: Vec<isize>,
}

fn class_of(hwnd: HWND) -> String {
    let mut buf = [0u16; 256];
    let n = unsafe { GetClassNameW(hwnd, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

pub fn title_of(hwnd: isize) -> String {
    let hwnd = HWND(hwnd as *mut _);
    unsafe {
        let n = GetWindowTextLengthW(hwnd);
        let mut buf = vec![0u16; n.max(0) as usize + 1];
        let n = GetWindowTextW(hwnd, &mut buf);
        String::from_utf16_lossy(&buf[..n.max(0) as usize])
    }
}

unsafe extern "system" fn enum_proc(hwnd: HWND, lp: LPARAM) -> BOOL {
    let f = unsafe { &mut *(lp.0 as *mut Find) };
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    let pid_ok = f.pid.is_none_or(|p| p == pid);
    let class_ok = f
        .class
        .as_ref()
        .is_none_or(|c| class_of(hwnd).encode_utf16().eq(c.iter().copied()));
    if pid_ok && class_ok && unsafe { IsWindowVisible(hwnd) }.as_bool() {
        f.found.push(hwnd.0 as isize);
    }
    BOOL(1)
}

/// 进程的可见顶层窗口。
pub fn windows_of(pid: u32) -> Vec<isize> {
    let mut f = Find {
        pid: Some(pid),
        class: None,
        found: Vec::new(),
    };
    unsafe {
        let _ = EnumWindows(Some(enum_proc), LPARAM(&mut f as *mut _ as isize));
    }
    f.found
}

/// 所有可见的顶层窗口。
pub fn all_windows() -> Vec<isize> {
    let mut f = Find {
        pid: None,
        class: None,
        found: Vec::new(),
    };
    unsafe {
        let _ = EnumWindows(Some(enum_proc), LPARAM(&mut f as *mut _ as isize));
    }
    f.found
}

/// 装着的键盘布局里语言是 `langid` 的那个（例如 0x0804 简体中文）。
pub fn layout_for(langid: u16) -> Option<isize> {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyboardLayoutList, HKL};
    unsafe {
        let n = GetKeyboardLayoutList(None);
        let mut v = vec![HKL::default(); n.max(0) as usize];
        GetKeyboardLayoutList(Some(&mut v));
        v.into_iter()
            .find(|h| (h.0 as usize & 0xFFFF) as u16 == langid)
            .map(|h| h.0 as isize)
    }
}

/// 让窗口切换到这个键盘布局（输入法），等它生效。
pub fn switch_layout(hwnd: isize, hkl: isize) -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::GetKeyboardLayout;
    use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_INPUTLANGCHANGEREQUEST};
    let h = HWND(hwnd as *mut _);
    unsafe {
        let _ = PostMessageW(Some(h), WM_INPUTLANGCHANGEREQUEST, WPARAM(0), LPARAM(hkl));
        let tid = GetWindowThreadProcessId(h, None);
        wait_until(2000, || GetKeyboardLayout(tid).0 as isize == hkl)
    }
}

/// 按类名找可见的顶层窗口。
pub fn windows_of_class(class: &str) -> Vec<isize> {
    let mut f = Find {
        pid: None,
        class: Some(class.encode_utf16().collect()),
        found: Vec::new(),
    };
    unsafe {
        let _ = EnumWindows(Some(enum_proc), LPARAM(&mut f as *mut _ as isize));
    }
    f.found
}

/// 窗口里某个类名的子窗口（例如记事本的 `Edit`、`RichEditD2DPT`）。
pub fn child_of_class(parent: isize, class: &str) -> Option<isize> {
    let mut f = Find {
        pid: None,
        class: Some(class.encode_utf16().collect()),
        found: Vec::new(),
    };
    unsafe {
        let _ = EnumChildWindows(
            Some(HWND(parent as *mut _)),
            Some(enum_proc),
            LPARAM(&mut f as *mut _ as isize),
        );
    }
    f.found.first().copied()
}

/// 用 `WM_GETTEXT` 读一个窗口（编辑框）的全部文字，不经过 UIA。
pub fn window_text(hwnd: isize) -> String {
    let hwnd = HWND(hwnd as *mut _);
    unsafe {
        let mut len = 0usize;
        let _ = SendMessageTimeoutW(
            hwnd,
            WM_GETTEXTLENGTH,
            WPARAM(0),
            LPARAM(0),
            SMTO_ABORTIFHUNG,
            1000,
            Some(&mut len),
        );
        let mut buf = vec![0u16; len + 1];
        let mut got = 0usize;
        let _ = SendMessageTimeoutW(
            hwnd,
            WM_GETTEXT,
            WPARAM(buf.len()),
            LPARAM(buf.as_mut_ptr() as isize),
            SMTO_ABORTIFHUNG,
            1000,
            Some(&mut got),
        );
        String::from_utf16_lossy(&buf[..got.min(len)])
    }
}

pub fn foreground_window() -> isize {
    unsafe { GetForegroundWindow().0 as isize }
}

/// 把窗口拉到前台（测试进程不是前台时，系统默认不让设：先挂到当前前台线程的输入上）。
pub fn bring_to_front(hwnd: isize) -> bool {
    let hwnd = HWND(hwnd as *mut _);
    unsafe {
        if GetForegroundWindow() == hwnd {
            return true;
        }
        let fg = GetForegroundWindow();
        let fg_tid = GetWindowThreadProcessId(fg, None);
        let me = GetCurrentThreadId();
        let attached = fg_tid != 0 && fg_tid != me && AttachThreadInput(me, fg_tid, true).as_bool();
        let _ = ShowWindow(hwnd, SW_RESTORE);
        let _ = BringWindowToTop(hwnd);
        let _ = SetForegroundWindow(hwnd);
        if attached {
            let _ = AttachThreadInput(me, fg_tid, false);
        }
        wait_until(2000, || GetForegroundWindow() == hwnd)
    }
}

fn key_input(vk: u16, up: bool) -> INPUT {
    let mut flags = KEYBD_EVENT_FLAGS(0);
    if up {
        flags |= KEYEVENTF_KEYUP;
    }
    if crate::keymap::is_extended(u32::from(vk)) {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(vk),
                wScan: unsafe { MapVirtualKeyW(u32::from(vk), MAPVK_VK_TO_VSC) } as u16,
                dwFlags: flags,
                time: 0,
                // 不带标记：像用户按的
                dwExtraInfo: 0,
            },
        },
    }
}

fn send(inputs: &[INPUT]) -> u32 {
    unsafe { SendInput(inputs, std::mem::size_of::<INPUT>() as i32) }
}

/// 像用户一样按一个键（按下、抬起）。
pub fn tap(vk: u16) {
    send(&[key_input(vk, false), key_input(vk, true)]);
}

/// 按住 `modifier` 按 `vk`。
pub fn chord(modifier: u16, vk: u16) {
    send(&[
        key_input(modifier, false),
        key_input(vk, false),
        key_input(vk, true),
        key_input(modifier, true),
    ]);
}

/// 像人一样按组合键：按住 `modifier`，按一下 `vk`，过 `hold_ms` 再松开 `modifier`
/// （一整批同时发出去时，worker 来不及在用户松开之前看到修饰键，和真人不一样）。
pub fn chord_hold(modifier: u16, vk: u16, hold_ms: u64) {
    send(&[
        key_input(modifier, false),
        key_input(vk, false),
        key_input(vk, true),
    ]);
    std::thread::sleep(Duration::from_millis(hold_ms));
    send(&[key_input(modifier, true)]);
}

/// 这个键现在（在系统看来）是不是按着的。
pub fn modifier_down(vk: u16) -> bool {
    unsafe {
        windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(i32::from(vk)) as u16 & 0x8000
            != 0
    }
}

/// 把可能卡住的修饰键都抬起来（测试开始和结束时）。
pub fn release_modifiers() {
    let ups: Vec<INPUT> = [
        0x10u16, 0x11, 0x12, 0xA0, 0xA1, 0xA2, 0xA3, 0xA4, 0xA5, 0x5B, 0x5C,
    ]
    .iter()
    .filter(|vk| modifier_down(**vk))
    .map(|vk| key_input(*vk, true))
    .collect();
    if !ups.is_empty() {
        send(&ups);
    }
}

pub fn key_down(vk: u16) {
    send(&[key_input(vk, false)]);
}

pub fn key_up(vk: u16) {
    send(&[key_input(vk, true)]);
}

/// 像用户一样打一串 ASCII 字母、数字、空格（美式键盘的虚拟键码；大写字母按 Shift）。
pub fn type_ascii(text: &str, gap_ms: u64) {
    for c in text.chars() {
        let (vk, shift) = match c {
            'a'..='z' => (c.to_ascii_uppercase() as u16, false),
            'A'..='Z' => (c as u16, true),
            '0'..='9' => (c as u16, false),
            ' ' => (0x20, false),
            '.' => (0xBE, false),
            ',' => (0xBC, false),
            _ => continue,
        };
        if shift {
            chord(0x10, vk);
        } else {
            tap(vk);
        }
        if gap_ms > 0 {
            std::thread::sleep(Duration::from_millis(gap_ms));
        }
    }
}

/// 不经过键盘布局直接打字（`KEYEVENTF_UNICODE`，不带我们的标记）。
pub fn type_unicode(text: &str) {
    let mut v = Vec::new();
    for u in text.encode_utf16() {
        for up in [false, true] {
            v.push(INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: VIRTUAL_KEY(0),
                        wScan: u,
                        dwFlags: if up {
                            KEYEVENTF_UNICODE | KEYEVENTF_KEYUP
                        } else {
                            KEYEVENTF_UNICODE
                        },
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            });
        }
    }
    send(&v);
}

/// 窗口还在不在、可不可见。
pub fn visible(hwnd: isize) -> bool {
    unsafe { IsWindowVisible(HWND(hwnd as *mut _)).as_bool() }
}

/// 读焦点输入框（直接在当前线程用 UIA，测试和探测用；应用里走带超时的专用线程）。
pub fn read_focused(max_before: usize) -> Result<crate::uia::Raw, String> {
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let uia = crate::uia::create().ok_or("CoCreateInstance(CUIAutomation) failed")?;
    crate::uia::read_focused(&uia, max_before).map_err(|e| format!("{e:?}"))
}

pub use crate::uia::Raw;

/// 剪贴板里的文字（文字翻译的测试核对剪贴板用）。
pub fn clipboard_text() -> Option<String> {
    crate::writer::read_text()
}

/// 往剪贴板放一段文字（测试准备「用户原来的剪贴板」用）。
pub fn set_clipboard_text(text: &str) -> bool {
    crate::writer::put_text(text).is_ok()
}
