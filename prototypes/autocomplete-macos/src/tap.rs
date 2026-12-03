//! 键盘拦截：CGEventTap（会话级、主动过滤模式）。
//!
//! - 所有按键都放行，同时通知工作线程「用户在打字」（重置停顿计时、隐藏灰字）；
//! - 只有「灰字正在显示」且按下的是不带修饰键的 Tab 时，吞掉这个 Tab（回调返回 NULL），通知工作线程接受联想；
//!   对应的 Tab 抬起事件也一起吞掉，免得应用收到半个按键；
//! - 自己合成的按键（带 SYNTHETIC_MARK）直接放行，不当作用户输入。
//!
//! 需要「输入监控」权限（创建拦截）；主动过滤模式（能吞事件）在新系统上还需要「辅助功能」权限。
//! 拦截回调跑在单独线程的 RunLoop 上：回调慢会拖慢整个系统的键盘输入，所以回调里只做原子读写和发消息。

#![allow(non_upper_case_globals)]
use crate::ffi::*;
use crate::logic::keycode;
use crate::system::SYNTHETIC_MARK;
use core_foundation::base::kCFAllocatorDefault;
use core_foundation::runloop::{kCFRunLoopCommonModes, CFRunLoop, CFRunLoopAddSource, CFRunLoopGetCurrent};
use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicU64, Ordering};
use std::sync::mpsc::Sender;
use std::sync::OnceLock;

#[derive(Debug)]
pub enum Ev {
    /// 用户按了一个键（keycode、是否带 ⌘⌃⌥、是否自动重复）
    Key { code: i64, modifiers: bool },
    /// 鼠标点击：光标可能移走了
    Mouse,
    /// Tab 被吞掉，接受联想
    Accept,
    /// 定时检查：主线程报告当前输入源
    InputSource { cjk: bool },
}

/// 灰字是否正在显示（工作线程写，拦截回调读）
pub static SUGGESTION_VISIBLE: AtomicBool = AtomicBool::new(false);
/// 用户每按一个键 / 点一下鼠标加 1。工作线程请求模型前后各读一次，变了就说明结果已经过期。
pub static INPUT_SEQ: AtomicU64 = AtomicU64::new(0);
static SWALLOWED_TAB_DOWN: AtomicBool = AtomicBool::new(false);
static TX: OnceLock<Sender<Ev>> = OnceLock::new();
static TAP: AtomicPtr<std::ffi::c_void> = AtomicPtr::new(std::ptr::null_mut());

extern "C" fn callback(_proxy: CGEventTapProxy, etype: u32, event: CGEventRef, _user: *mut std::ffi::c_void) -> CGEventRef {
    // 回调太慢或用户输入安全事件时系统会停掉拦截，要重新打开
    if etype == kCGEventTapDisabledByTimeout || etype == kCGEventTapDisabledByUserInput {
        let tap = TAP.load(Ordering::SeqCst);
        if !tap.is_null() {
            unsafe { CGEventTapEnable(tap, true) };
        }
        eprintln!("[tap] 拦截被系统停用（类型 {etype:#x}），已重新打开");
        return event;
    }
    let mark = unsafe { CGEventGetIntegerValueField(event, kCGEventSourceUserData) };
    if mark == SYNTHETIC_MARK {
        return event;
    }
    let tx = match TX.get() {
        Some(t) => t,
        None => return event,
    };
    match etype {
        kCGEventKeyDown => {
            let code = unsafe { CGEventGetIntegerValueField(event, kCGKeyboardEventKeycode) };
            let flags = unsafe { CGEventGetFlags(event) };
            // ⌘⌃⌥ 算修饰键（快捷键）；Shift 只是大写，照常算打字，但 Shift+Tab 不接受联想
            let modifiers = flags & (kCGEventFlagMaskCommand | kCGEventFlagMaskControl | kCGEventFlagMaskAlternate) != 0;
            let shift = flags & kCGEventFlagMaskShift != 0;
            if code == keycode::TAB && !modifiers && !shift && SUGGESTION_VISIBLE.load(Ordering::SeqCst) {
                SUGGESTION_VISIBLE.store(false, Ordering::SeqCst);
                SWALLOWED_TAB_DOWN.store(true, Ordering::SeqCst);
                let _ = tx.send(Ev::Accept);
                return std::ptr::null_mut(); // 吞掉
            }
            INPUT_SEQ.fetch_add(1, Ordering::SeqCst);
            let _ = tx.send(Ev::Key { code, modifiers });
        }
        kCGEventKeyUp => {
            let code = unsafe { CGEventGetIntegerValueField(event, kCGKeyboardEventKeycode) };
            if code == keycode::TAB && SWALLOWED_TAB_DOWN.swap(false, Ordering::SeqCst) {
                return std::ptr::null_mut();
            }
        }
        kCGEventLeftMouseDown | kCGEventRightMouseDown => {
            INPUT_SEQ.fetch_add(1, Ordering::SeqCst);
            let _ = tx.send(Ev::Mouse);
        }
        _ => {}
    }
    event
}

/// 在新线程里创建拦截并跑它的 RunLoop。失败（没有权限）返回 Err。
pub fn spawn(tx: Sender<Ev>) -> Result<(), String> {
    TX.set(tx).map_err(|_| "tap 已经启动过".to_string())?;
    let (ok_tx, ok_rx) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("event-tap".into())
        .spawn(move || {
            let mask: u64 = (1 << kCGEventKeyDown) | (1 << kCGEventKeyUp) | (1 << kCGEventLeftMouseDown) | (1 << kCGEventRightMouseDown);
            let tap = unsafe {
                CGEventTapCreate(
                    kCGSessionEventTap,
                    kCGHeadInsertEventTap,
                    kCGEventTapOptionDefault,
                    mask,
                    callback,
                    std::ptr::null_mut(),
                )
            };
            if tap.is_null() {
                let _ = ok_tx.send(Err("CGEventTapCreate 返回空：没有「输入监控」/「辅助功能」权限".to_string()));
                return;
            }
            TAP.store(tap, Ordering::SeqCst);
            unsafe {
                let src = CFMachPortCreateRunLoopSource(kCFAllocatorDefault, tap, 0);
                CFRunLoopAddSource(CFRunLoopGetCurrent(), src, kCFRunLoopCommonModes);
                CGEventTapEnable(tap, true);
            }
            let _ = ok_tx.send(Ok(()));
            CFRunLoop::run_current();
        })
        .map_err(|e| e.to_string())?;
    ok_rx.recv().map_err(|e| e.to_string())?
}
