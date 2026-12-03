//! `KeyInterceptor` 的 Windows 实现：自己线程上的低级键盘 / 鼠标钩子。
//!
//! - 回调在装钩子的线程上执行（系统把事件发给这个线程的消息循环），所以状态放在 thread-local 里，不加锁；
//!   回调里只有几次 `GetAsyncKeyState`、`KeySink` 的原子操作和一次通道发送。
//! - **只有 `KeySink` 说吞才回 1，其余一律 `CallNextHookEx`。** 回调 panic 也放行。
//! - 回调超过 `LowLevelHooksTimeout`（最多 1 秒）系统会**静默**摘掉钩子。`maintain`（runner 每 5 秒调一次）
//!   比较系统最近一次输入的时间和钩子最近见到的事件：系统有更新的输入、钩子却 1 秒以上没见到 → 先装新的再卸旧的。

use crate::keymap::{self, VK_CAPITAL, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT};
use crate::process;
use spext_core::autocomplete::assist::runner::KeySink;
use spext_core::autocomplete::assist::{Key, KeyEvent, KeyInterceptor, Mods};
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::channel;
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::System::Threading::{
    GetCurrentThread, GetCurrentThreadId, SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyState, GetLastInputInfo, LASTINPUTINFO,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetMessageW, PeekMessageW, PostThreadMessageW,
    SetWindowsHookExW, TranslateMessage, UnhookWindowsHookEx, HHOOK, KBDLLHOOKSTRUCT,
    LLKHF_ALTDOWN, MSG, MSLLHOOKSTRUCT, PM_NOREMOVE, WH_KEYBOARD_LL, WH_MOUSE_LL, WM_APP,
    WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN, WM_MBUTTONDOWN, WM_QUIT, WM_RBUTTONDOWN, WM_SYSKEYDOWN,
    WM_SYSKEYUP, WM_USER, WM_XBUTTONDOWN,
};

/// 让钩子线程重装钩子（先装新的再卸旧的）。
const WM_REINSTALL: u32 = WM_APP + 0x51;
/// 测试用：卸掉钩子但不告诉任何人（模拟系统静默摘掉）。
const WM_DROP_SILENTLY: u32 = WM_APP + 0x52;
/// 吞了一个按着 Alt 的键（Alt+→ 按词接受）：在钩子线程上补发遮罩键（见 `writer::mask_alt`）。
const WM_MASK_ALT: u32 = WM_APP + 0x53;
/// 钩子 1 秒以上没见到系统已经收到的输入，就认为它被摘掉了。
const STALE_MS: u32 = 1000;

/// 钩子的统计（诊断和测试用；只有原子量）。
#[derive(Debug, Default)]
pub struct HookStats {
    /// 钩子最近一次见到键盘或鼠标事件的 `GetTickCount`
    pub last_event_tick: AtomicU32,
    /// 装上（或重装）的 `GetTickCount`
    pub installed_tick: AtomicU32,
    /// 见到的键盘事件（按下和抬起）
    pub key_events: AtomicU64,
    /// 吞掉的键盘事件
    pub swallowed: AtomicU64,
    /// 因为发现钩子没了而重装的次数
    pub reinstalls: AtomicU32,
    /// 钩子线程在跑、钩子装着
    pub running: AtomicBool,
    /// 钩子线程的线程号（测试用）
    pub thread_id: AtomicU32,
}

struct State {
    sink: KeySink,
    stats: Arc<HookStats>,
    down: [bool; 256],
    kb: Option<HHOOK>,
    mouse: Option<HHOOK>,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

fn pressed(vk: u32) -> bool {
    unsafe { (GetAsyncKeyState(vk as i32) as u16 & 0x8000) != 0 }
}

fn mods(alt_flag: bool) -> Mods {
    Mods {
        // Windows 的快捷键主修饰键是 Ctrl（控制器约定填进 cmd）；Win 键填进 ctrl，同样算快捷键
        cmd: pressed(VK_CONTROL),
        ctrl: pressed(VK_LWIN) || pressed(VK_RWIN),
        alt: alt_flag || pressed(VK_MENU),
        shift: pressed(VK_SHIFT),
    }
}

/// 键盘事件 → 吞不吞。
fn on_key(st: &mut State, msg: u32, k: &KBDLLHOOKSTRUCT) -> bool {
    st.stats
        .last_event_tick
        .store(unsafe { GetTickCount() }, Ordering::SeqCst);
    st.stats.key_events.fetch_add(1, Ordering::Relaxed);
    let vk = k.vkCode;
    let idx = (vk & 0xFF) as usize;
    let synthetic = keymap::is_synthetic(k.dwExtraInfo);
    match msg {
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            let repeat = st.down[idx];
            st.down[idx] = true;
            if synthetic || keymap::is_modifier(vk) {
                return false;
            }
            let m = mods(k.flags.0 & LLKHF_ALTDOWN.0 != 0);
            let caps = unsafe { GetKeyState(VK_CAPITAL as i32) } & 1 != 0;
            let key = keymap::key_of(vk);
            let ev = KeyEvent {
                key,
                code: vk,
                mods: m,
                repeat,
                text: if m.shortcut() || m.alt || key == Key::Other {
                    None
                } else {
                    keymap::char_of(vk, m.shift, caps)
                },
                synthetic: false,
            };
            let swallow = st.sink.key_down(&ev);
            if swallow && m.alt {
                // 被吞的键系统看不到：用户松开 Alt 时系统以为是单独敲了一下 Alt，会激活菜单栏（CI 上记事本
                // 因此吃掉了写进去的第一个字）。回调里不做注入，发消息给本线程，回调返回后马上补一个遮罩键；
                // 真人按住 Alt 的时间远比这长。
                unsafe {
                    let _ =
                        PostThreadMessageW(GetCurrentThreadId(), WM_MASK_ALT, WPARAM(0), LPARAM(0));
                }
            }
            swallow
        }
        WM_KEYUP | WM_SYSKEYUP => {
            st.down[idx] = false;
            if synthetic {
                return false;
            }
            st.sink.key_up(vk)
        }
        _ => false,
    }
}

unsafe extern "system" fn keyboard_proc(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code >= 0 && lp.0 != 0 {
        let k = unsafe { *(lp.0 as *const KBDLLHOOKSTRUCT) };
        let swallow = std::panic::catch_unwind(|| {
            STATE.with(|s| match s.try_borrow_mut() {
                Ok(mut g) => g.as_mut().is_some_and(|st| {
                    let sw = on_key(st, wp.0 as u32, &k);
                    if sw {
                        st.stats.swallowed.fetch_add(1, Ordering::Relaxed);
                    }
                    sw
                }),
                Err(_) => false,
            })
        })
        .unwrap_or(false);
        if swallow {
            return LRESULT(1);
        }
    }
    unsafe { CallNextHookEx(None, code, wp, lp) }
}

unsafe extern "system" fn mouse_proc(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code >= 0 {
        let msg = wp.0 as u32;
        let _ = std::panic::catch_unwind(|| {
            STATE.with(|s| {
                if let Ok(g) = s.try_borrow() {
                    if let Some(st) = g.as_ref() {
                        st.stats
                            .last_event_tick
                            .store(unsafe { GetTickCount() }, Ordering::SeqCst);
                        if matches!(
                            msg,
                            WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN
                        ) {
                            let m = unsafe { &*(lp.0 as *const MSLLHOOKSTRUCT) };
                            if !keymap::is_synthetic(m.dwExtraInfo) {
                                st.sink.mouse_down();
                            }
                        }
                    }
                }
            })
        });
    }
    unsafe { CallNextHookEx(None, code, wp, lp) }
}

fn install() -> Result<(HHOOK, HHOOK), String> {
    unsafe {
        let kb = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_proc), None, 0)
            .map_err(|e| format!("SetWindowsHookEx(WH_KEYBOARD_LL): {e}"))?;
        match SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), None, 0) {
            Ok(m) => Ok((kb, m)),
            Err(e) => {
                let _ = UnhookWindowsHookEx(kb);
                Err(format!("SetWindowsHookEx(WH_MOUSE_LL): {e}"))
            }
        }
    }
}

fn unhook(st: &mut State) {
    unsafe {
        if let Some(h) = st.kb.take() {
            let _ = UnhookWindowsHookEx(h);
        }
        if let Some(h) = st.mouse.take() {
            let _ = UnhookWindowsHookEx(h);
        }
    }
}

fn thread_main(
    sink: KeySink,
    stats: Arc<HookStats>,
    ready: std::sync::mpsc::Sender<Result<u32, String>>,
) {
    unsafe {
        // 应用里转写很忙时，钩子线程也要排得上队（回调慢了系统会摘掉钩子）
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
        // 先建好消息队列，PostThreadMessage 才不会丢
        let mut msg = MSG::default();
        let _ = PeekMessageW(&mut msg, None, WM_USER, WM_USER, PM_NOREMOVE);
    }
    let (kb, mouse) = match install() {
        Ok(h) => h,
        Err(e) => {
            let _ = ready.send(Err(e));
            return;
        }
    };
    let tid = unsafe { GetCurrentThreadId() };
    stats.thread_id.store(tid, Ordering::SeqCst);
    let now = unsafe { GetTickCount() };
    stats.installed_tick.store(now, Ordering::SeqCst);
    stats.last_event_tick.store(now, Ordering::SeqCst);
    stats.running.store(true, Ordering::SeqCst);
    STATE.with(|s| {
        *s.borrow_mut() = Some(State {
            sink,
            stats: stats.clone(),
            down: [false; 256],
            kb: Some(kb),
            mouse: Some(mouse),
        })
    });
    let ime_hook = crate::ime::watch();
    let _ = ready.send(Ok(tid));
    let mut msg = MSG::default();
    loop {
        let r = unsafe { GetMessageW(&mut msg, None, 0, 0) };
        if r.0 <= 0 || msg.message == WM_QUIT {
            break;
        }
        match msg.message {
            WM_REINSTALL => STATE.with(|s| {
                if let Some(st) = s.borrow_mut().as_mut() {
                    // 先装新的再卸旧的，中间没有空档
                    match install() {
                        Ok((kb, mouse)) => {
                            let old = (st.kb.replace(kb), st.mouse.replace(mouse));
                            unsafe {
                                if let Some(h) = old.0 {
                                    let _ = UnhookWindowsHookEx(h);
                                }
                                if let Some(h) = old.1 {
                                    let _ = UnhookWindowsHookEx(h);
                                }
                            }
                            // 摘掉期间的抬起可能漏了
                            st.down = [false; 256];
                            st.sink.reenabled();
                            let now = unsafe { GetTickCount() };
                            st.stats.installed_tick.store(now, Ordering::SeqCst);
                            st.stats.last_event_tick.store(now, Ordering::SeqCst);
                            st.stats.reinstalls.fetch_add(1, Ordering::SeqCst);
                            log::warn!("spext assist: the low-level keyboard hook was gone (probably removed by Windows after a timeout); reinstalled");
                        }
                        Err(e) => log::warn!("spext assist: reinstalling the keyboard hook failed: {e}"),
                    }
                }
            }),
            WM_MASK_ALT => crate::writer::mask_alt(),
            WM_DROP_SILENTLY => STATE.with(|s| {
                if let Some(st) = s.borrow_mut().as_mut() {
                    unhook(st);
                }
            }),
            _ => unsafe {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            },
        }
    }
    STATE.with(|s| {
        if let Some(mut st) = s.borrow_mut().take() {
            unhook(&mut st);
        }
    });
    if let Some(h) = ime_hook {
        crate::ime::unwatch(h);
    }
    stats.running.store(false, Ordering::SeqCst);
}

/// 低级键盘 / 鼠标钩子。
pub struct WinHook {
    thread: Option<(JoinHandle<()>, u32)>,
    stats: Arc<HookStats>,
    own_il: Option<u32>,
}

impl Default for WinHook {
    fn default() -> Self {
        Self::new()
    }
}

impl WinHook {
    pub fn new() -> Self {
        Self {
            thread: None,
            stats: Arc::new(HookStats::default()),
            own_il: None,
        }
    }

    /// 统计（装箱交给 runner 之前拿一份，测试和诊断用）。
    pub fn stats(&self) -> Arc<HookStats> {
        self.stats.clone()
    }

    /// 测试用：在钩子线程上卸掉钩子、不改任何状态，模拟「系统静默摘掉了钩子」。
    #[doc(hidden)]
    pub fn drop_silently(tid: u32) {
        unsafe {
            let _ = PostThreadMessageW(tid, WM_DROP_SILENTLY, WPARAM(0), LPARAM(0));
        }
    }

    /// 钩子线程的线程号（测试用）。
    pub fn thread_id(&self) -> Option<u32> {
        self.thread.as_ref().map(|t| t.1)
    }

    /// 钩子看起来没了：系统收到过比钩子见到的更新的输入，并且差了 1 秒以上。
    fn looks_dead(&mut self) -> bool {
        let mut lii = LASTINPUTINFO {
            cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
            dwTime: 0,
        };
        if !unsafe { GetLastInputInfo(&mut lii) }.as_bool() {
            return false;
        }
        let seen = self.stats.last_event_tick.load(Ordering::SeqCst);
        let installed = self.stats.installed_tick.load(Ordering::SeqCst);
        let behind = lii.dwTime.wrapping_sub(seen) as i32;
        let since_install = lii.dwTime.wrapping_sub(installed) as i32;
        if behind <= STALE_MS as i32 || since_install <= STALE_MS as i32 {
            return false;
        }
        // 前台是管理员窗口时，输入本来就不经过我们的钩子：不算
        let own = *self.own_il.get_or_insert_with(process::own_integrity);
        !process::foreground().is_some_and(|fg| process::is_higher(fg.pid, own))
    }
}

impl KeyInterceptor for WinHook {
    fn start(&mut self, sink: KeySink) -> Result<(), String> {
        self.stop();
        let (tx, rx) = channel();
        let stats = self.stats.clone();
        let handle = std::thread::Builder::new()
            .name("spext-hook".into())
            .spawn(move || thread_main(sink, stats, tx))
            .map_err(|e| e.to_string())?;
        match rx.recv_timeout(Duration::from_secs(3)) {
            Ok(Ok(tid)) => {
                self.thread = Some((handle, tid));
                Ok(())
            }
            Ok(Err(e)) => {
                let _ = handle.join();
                Err(e)
            }
            Err(_) => Err("keyboard hook thread did not start".into()),
        }
    }

    fn stop(&mut self) {
        if let Some((handle, tid)) = self.thread.take() {
            unsafe {
                let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
            }
            let _ = handle.join();
        }
    }

    fn maintain(&mut self) {
        let Some((_, tid)) = self.thread.as_ref() else {
            return;
        };
        let tid = *tid;
        if self.looks_dead() {
            unsafe {
                let _ = PostThreadMessageW(tid, WM_REINSTALL, WPARAM(0), LPARAM(0));
            }
        }
    }
}

impl Drop for WinHook {
    fn drop(&mut self) {
        self.stop();
    }
}
