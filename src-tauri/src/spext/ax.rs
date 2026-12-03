//! macOS 辅助功能接口：读前台输入框光标前的文字（「修正上一句」判断能不能在原处替换，见 `fix.rs`）。
//!
//! 只读，不改任何东西。Handy 粘贴本来就要辅助功能权限，这里不需要新的权限。有的应用不提供输入框的
//! 内容（读不到就当「不能替换」，只放剪贴板）。

use std::ffi::c_void;

type CFTypeRef = *const c_void;
type CFStringRef = *const c_void;
type AXUIElementRef = *const c_void;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct CFRange {
    location: isize,
    length: isize,
}

const K_CF_STRING_ENCODING_UTF8: u32 = 0x0800_0100;
const K_AX_VALUE_CF_RANGE_TYPE: u32 = 4;
const K_AX_ERROR_SUCCESS: i32 = 0;

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    fn AXUIElementCreateSystemWide() -> AXUIElementRef;
    fn AXUIElementCopyAttributeValue(
        element: AXUIElementRef,
        attribute: CFStringRef,
        value: *mut CFTypeRef,
    ) -> i32;
    fn AXUIElementGetPid(element: AXUIElementRef, pid: *mut i32) -> i32;
    fn AXUIElementSetMessagingTimeout(element: AXUIElementRef, timeout: f32) -> i32;
    fn AXValueGetType(value: CFTypeRef) -> u32;
    fn AXValueGetValue(value: CFTypeRef, the_type: u32, value_ptr: *mut c_void) -> u8;
}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    fn CFRelease(cf: CFTypeRef);
    fn CFGetTypeID(cf: CFTypeRef) -> usize;
    fn CFStringGetTypeID() -> usize;
    fn CFStringGetLength(s: CFStringRef) -> isize;
    fn CFStringGetCharacters(s: CFStringRef, range: CFRange, buffer: *mut u16);
    fn CFStringCreateWithBytes(
        alloc: *const c_void,
        bytes: *const u8,
        num_bytes: isize,
        encoding: u32,
        is_external: u8,
    ) -> CFStringRef;
}

/// 自己拥有的 CF 对象，离开作用域时释放。
struct Owned(CFTypeRef);

impl Drop for Owned {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: 只包装 Create / Copy 得到的、自己持有的引用
            unsafe { CFRelease(self.0) }
        }
    }
}

fn cfstr(s: &str) -> Owned {
    // SAFETY: 字节和长度来自同一个 &str
    Owned(unsafe {
        CFStringCreateWithBytes(
            std::ptr::null(),
            s.as_ptr(),
            s.len() as isize,
            K_CF_STRING_ENCODING_UTF8,
            0,
        )
    })
}

fn copy_attr(el: AXUIElementRef, name: &str) -> Option<Owned> {
    let attr = cfstr(name);
    if attr.0.is_null() || el.is_null() {
        return None;
    }
    let mut out: CFTypeRef = std::ptr::null();
    // SAFETY: el 是有效的 AXUIElement，attr 是有效的 CFString，out 由调用方释放
    let err = unsafe { AXUIElementCopyAttributeValue(el, attr.0, &mut out) };
    (err == K_AX_ERROR_SUCCESS && !out.is_null()).then_some(Owned(out))
}

fn utf16_of(s: CFTypeRef) -> Option<Vec<u16>> {
    // SAFETY: 先确认是 CFString 再读
    unsafe {
        if CFGetTypeID(s) != CFStringGetTypeID() {
            return None;
        }
        let len = CFStringGetLength(s);
        let mut buf = vec![0u16; len.max(0) as usize];
        CFStringGetCharacters(
            s,
            CFRange {
                location: 0,
                length: len,
            },
            buf.as_mut_ptr(),
        );
        Some(buf)
    }
}

fn range_of(v: CFTypeRef) -> Option<CFRange> {
    let mut r = CFRange::default();
    // SAFETY: 先确认是 CFRange 类型的 AXValue
    unsafe {
        if AXValueGetType(v) != K_AX_VALUE_CF_RANGE_TYPE {
            return None;
        }
        (AXValueGetValue(
            v,
            K_AX_VALUE_CF_RANGE_TYPE,
            &mut r as *mut CFRange as *mut c_void,
        ) != 0)
            .then_some(r)
    }
}

/// 前台的输入框。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Focus {
    /// 前台应用的进程号
    pub pid: i32,
    /// 光标前面的文字。读不到、或选中了一段文字时为 `None`
    pub before_caret: Option<String>,
}

/// 读前台应用和它的输入框。没有辅助功能权限、没有前台应用时为 `None`。
pub fn focused() -> Option<Focus> {
    // SAFETY: 系统级元素，自己持有
    let sys = Owned(unsafe { AXUIElementCreateSystemWide() });
    if sys.0.is_null() {
        return None;
    }
    // 卡住的应用最多等 0.3 秒
    // SAFETY: sys 有效
    unsafe { AXUIElementSetMessagingTimeout(sys.0, 0.3) };
    let app = copy_attr(sys.0, "AXFocusedApplication")?;
    let mut pid = 0;
    // SAFETY: app 是 AXUIElement
    if unsafe { AXUIElementGetPid(app.0, &mut pid) } != K_AX_ERROR_SUCCESS {
        return None;
    }
    let before_caret = (|| {
        let el = copy_attr(app.0, "AXFocusedUIElement")?;
        let value = copy_attr(el.0, "AXValue")?;
        let text = utf16_of(value.0)?;
        let range = copy_attr(el.0, "AXSelectedTextRange")?;
        let r = range_of(range.0)?;
        if r.length != 0 || r.location < 0 || r.location as usize > text.len() {
            return None;
        }
        Some(String::from_utf16_lossy(&text[..r.location as usize]))
    })();
    Some(Focus { pid, before_caret })
}

/// 前台应用的进程号。
pub fn frontmost_pid() -> Option<i32> {
    // SAFETY: 同上
    let sys = Owned(unsafe { AXUIElementCreateSystemWide() });
    if sys.0.is_null() {
        return None;
    }
    unsafe { AXUIElementSetMessagingTimeout(sys.0, 0.3) };
    let app = copy_attr(sys.0, "AXFocusedApplication")?;
    let mut pid = 0;
    (unsafe { AXUIElementGetPid(app.0, &mut pid) } == K_AX_ERROR_SUCCESS).then_some(pid)
}
