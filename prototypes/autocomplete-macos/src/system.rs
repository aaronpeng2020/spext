//! 系统状态：安全输入、当前输入源、屏幕上的窗口列表，以及往输入框里写字的几种办法。

use crate::ax::cfstring_from_ref;
use crate::ffi::*;
use crate::logic::Rect;
use core_foundation::array::CFArray;
use core_foundation::base::{CFType, TCFType};
use core_foundation::dictionary::CFDictionary;
use core_foundation::number::CFNumber;
use core_foundation::string::CFString;
use std::process::{Command, Stdio};
use std::time::Duration;

/// 我们自己发出的合成按键带上这个标记，事件拦截里看到就放行，避免把自己写的字当成用户打字。
pub const SYNTHETIC_MARK: i64 = 0x5350_4558; // "SPEX"

/// 有应用开了安全输入（密码框获得焦点、终端开了「安全键盘输入」等）时为 true。
/// 这时系统也不会把按键送给事件拦截，联想自然停掉；我们额外检查它，避免读上下文。
pub fn secure_input_enabled() -> bool {
    unsafe { IsSecureEventInputEnabled() != 0 }
}

/// 当前输入源：(类型, ID)。比如 ("TISTypeKeyboardInputMode", "com.apple.inputmethod.SCIM.ITABC")。
/// TIS 接口在新系统上要求在主线程调用。
pub fn current_input_source() -> (String, String) {
    unsafe {
        let src = TISCopyCurrentKeyboardInputSource();
        if src.is_null() {
            return (String::new(), String::new());
        }
        let t = cfstring_from_ref(TISGetInputSourceProperty(src, kTISPropertyInputSourceType)).unwrap_or_default();
        let id = cfstring_from_ref(TISGetInputSourceProperty(src, kTISPropertyInputModeID))
            .or_else(|| cfstring_from_ref(TISGetInputSourceProperty(src, kTISPropertyInputSourceID)))
            .unwrap_or_default();
        CFRelease(src as _);
        (t, id)
    }
}

#[derive(Debug, Clone)]
pub struct WindowInfo {
    pub owner: String,
    pub pid: i64,
    pub layer: i64,
    pub alpha: f64,
    pub bounds: Rect,
}

/// 屏幕上的窗口（不需要屏幕录制权限：窗口标题拿不到，但所属进程、层级、位置能拿到）。
pub fn on_screen_windows() -> Vec<WindowInfo> {
    let arr = unsafe { CGWindowListCopyWindowInfo(kCGWindowListOptionOnScreenOnly, 0) };
    if arr.is_null() {
        return vec![];
    }
    let arr: CFArray<CFDictionary<CFString, CFType>> = unsafe { CFArray::wrap_under_create_rule(arr) };
    let num = |d: &CFDictionary<CFString, CFType>, k: &str| -> Option<f64> {
        d.find(CFString::new(k)).and_then(|v| v.downcast::<CFNumber>()).and_then(|n| n.to_f64())
    };
    let mut out = vec![];
    for d in arr.iter() {
        let owner = d
            .find(CFString::new("kCGWindowOwnerName"))
            .and_then(|v| v.downcast::<CFString>())
            .map(|s| s.to_string())
            .unwrap_or_default();
        let bounds = d
            .find(CFString::new("kCGWindowBounds"))
            .and_then(|v| v.downcast::<CFDictionary>())
            .map(|b| {
                let b: CFDictionary<CFString, CFType> = unsafe { CFDictionary::wrap_under_get_rule(b.as_concrete_TypeRef()) };
                Rect {
                    x: num(&b, "X").unwrap_or(0.0),
                    y: num(&b, "Y").unwrap_or(0.0),
                    w: num(&b, "Width").unwrap_or(0.0),
                    h: num(&b, "Height").unwrap_or(0.0),
                }
            })
            .unwrap_or(Rect { x: 0.0, y: 0.0, w: 0.0, h: 0.0 });
        out.push(WindowInfo {
            owner,
            pid: num(&d, "kCGWindowOwnerPID").unwrap_or(-1.0) as i64,
            layer: num(&d, "kCGWindowLayer").unwrap_or(0.0) as i64,
            alpha: num(&d, "kCGWindowAlpha").unwrap_or(1.0),
            bounds,
        });
    }
    out
}

/// 输入法候选窗：属于输入法进程的、层级高于普通窗口的小窗口。
/// 这是辅助信号（组字时候选窗才出现），进程名因输入法而异，要在主人机器上确认。
pub fn ime_candidate_windows() -> Vec<WindowInfo> {
    const IME_OWNERS: [&str; 8] = ["SCIM", "TCIM", "Pinyin", "Sogou", "搜狗", "WeType", "微信输入法", "百度"];
    on_screen_windows()
        .into_iter()
        .filter(|w| w.layer > 0 && IME_OWNERS.iter().any(|k| w.owner.contains(k)))
        .collect()
}

fn post_key(code: u16, down: bool, flags: u64, text: Option<&[u16]>) {
    unsafe {
        let e = CGEventCreateKeyboardEvent(std::ptr::null_mut(), code, down);
        if e.is_null() {
            return;
        }
        CGEventSetFlags(e, flags);
        if let Some(t) = text {
            CGEventKeyboardSetUnicodeString(e, t.len(), t.as_ptr());
        }
        CGEventSetIntegerValueField(e, kCGEventSourceUserData, SYNTHETIC_MARK);
        CGEventPost(kCGHIDEventTap, e);
        CFRelease(e as _);
    }
}

/// 办法一：合成按键，每个事件带一段 Unicode 文字（不经过键盘布局）。
/// 每段最多 20 个 UTF-16 单元（系统对单个事件的长度有限制）。
pub fn insert_via_unicode_events(text: &str) {
    let u: Vec<u16> = text.encode_utf16().collect();
    for chunk in u.chunks(20) {
        post_key(0, true, 0, Some(chunk));
        post_key(0, false, 0, Some(chunk));
        std::thread::sleep(Duration::from_millis(4));
    }
}

/// 办法二：临时换剪贴板，模拟 ⌘V，再把原来的剪贴板文字放回去（非文字内容会丢，正式版要用 NSPasteboard 完整保存）。
pub fn insert_via_paste(text: &str) {
    let old = Command::new("pbpaste").output().map(|o| o.stdout).unwrap_or_default();
    let set = |data: &[u8]| {
        if let Ok(mut c) = Command::new("pbcopy").stdin(Stdio::piped()).spawn() {
            use std::io::Write;
            let _ = c.stdin.take().unwrap().write_all(data);
            let _ = c.wait();
        }
    };
    set(text.as_bytes());
    post_key(9, true, kCGEventFlagMaskCommand, None); // kVK_ANSI_V
    post_key(9, false, kCGEventFlagMaskCommand, None);
    std::thread::sleep(Duration::from_millis(200));
    set(&old);
}

pub fn main_display_height() -> f64 {
    unsafe { CGDisplayBounds(CGMainDisplayID()).size.height }
}
