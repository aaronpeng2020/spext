//! 读焦点输入框：光标前的文字、光标的屏幕位置、角色。只用公开的辅助功能接口。
//! 需要「辅助功能」权限（AXIsProcessTrusted() == true），否则所有调用都返回 kAXErrorAPIDisabled (-25211)。

use crate::ffi::*;
use crate::logic::{pick_caret, CaretSource, Rect};
use core_foundation::base::{CFType, CFTypeRef, TCFType};
use core_foundation::boolean::CFBoolean;
use core_foundation::string::{CFString, CFStringRef};
use std::ffi::c_void;
use std::time::Instant;

/// 持有一个 AXUIElementRef（CF 对象），Drop 时释放。
pub struct Element(AXUIElementRef);
unsafe impl Send for Element {}

impl Drop for Element {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { CFRelease(self.0 as CFTypeRef) }
        }
    }
}

fn cfstr(s: &str) -> CFString {
    CFString::new(s)
}

impl Element {
    pub fn system_wide() -> Element {
        let e = Element(unsafe { AXUIElementCreateSystemWide() });
        // 有的应用卡住时 AX 调用会等很久（默认 6 秒），联想场景宁可放弃
        unsafe { AXUIElementSetMessagingTimeout(e.0, 0.25) };
        e
    }

    pub fn application(pid: i32) -> Element {
        Element(unsafe { AXUIElementCreateApplication(pid) })
    }

    #[allow(dead_code)]
    pub fn raw(&self) -> AXUIElementRef {
        self.0
    }

    /// 读属性，返回 CF 对象（自己持有）。错误码原样返回方便诊断。
    pub fn attr(&self, name: &str) -> Result<CFType, AXError> {
        let mut v: CFTypeRef = std::ptr::null();
        let err = unsafe { AXUIElementCopyAttributeValue(self.0, cfstr(name).as_concrete_TypeRef(), &mut v) };
        if err != kAXErrorSuccess || v.is_null() {
            return Err(err);
        }
        Ok(unsafe { CFType::wrap_under_create_rule(v) })
    }

    pub fn param_attr(&self, name: &str, param: CFTypeRef) -> Result<CFType, AXError> {
        let mut v: CFTypeRef = std::ptr::null();
        let err = unsafe {
            AXUIElementCopyParameterizedAttributeValue(self.0, cfstr(name).as_concrete_TypeRef(), param, &mut v)
        };
        if err != kAXErrorSuccess || v.is_null() {
            return Err(err);
        }
        Ok(unsafe { CFType::wrap_under_create_rule(v) })
    }

    pub fn string(&self, name: &str) -> Option<String> {
        let v = self.attr(name).ok()?;
        v.downcast::<CFString>().map(|s| s.to_string())
    }

    pub fn element(&self, name: &str) -> Option<Element> {
        let v = self.attr(name).ok()?;
        let r = v.as_CFTypeRef();
        unsafe { core_foundation::base::CFRetain(r) };
        Some(Element(r as AXUIElementRef))
    }

    pub fn range(&self, name: &str) -> Option<CFRange> {
        let v = self.attr(name).ok()?;
        axvalue_range(v.as_CFTypeRef())
    }

    pub fn pid(&self) -> i32 {
        let mut pid = 0;
        unsafe { AXUIElementGetPid(self.0, &mut pid) };
        pid
    }

    pub fn bounds_for_range(&self, loc: isize, len: isize) -> Option<Rect> {
        let r = CFRange { location: loc, length: len };
        let param = unsafe { AXValueCreate(kAXValueCFRangeType, &r as *const _ as *const c_void) };
        let param = unsafe { CFType::wrap_under_create_rule(param as CFTypeRef) };
        let v = self.param_attr("AXBoundsForRange", param.as_CFTypeRef()).ok()?;
        axvalue_rect(v.as_CFTypeRef())
    }

    pub fn string_for_range(&self, loc: isize, len: isize) -> Option<String> {
        let r = CFRange { location: loc, length: len };
        let param = unsafe { AXValueCreate(kAXValueCFRangeType, &r as *const _ as *const c_void) };
        let param = unsafe { CFType::wrap_under_create_rule(param as CFTypeRef) };
        let v = self.param_attr("AXStringForRange", param.as_CFTypeRef()).ok()?;
        v.downcast::<CFString>().map(|s| s.to_string())
    }

    pub fn frame(&self) -> Option<Rect> {
        let pos = self.attr("AXPosition").ok()?;
        let size = self.attr("AXSize").ok()?;
        let mut p = CGPoint::default();
        let mut s = CGSize::default();
        unsafe {
            if !AXValueGetValue(pos.as_CFTypeRef() as AXValueRef, kAXValueCGPointType, &mut p as *mut _ as *mut c_void) {
                return None;
            }
            if !AXValueGetValue(size.as_CFTypeRef() as AXValueRef, kAXValueCGSizeType, &mut s as *mut _ as *mut c_void) {
                return None;
            }
        }
        Some(Rect { x: p.x, y: p.y, w: s.width, h: s.height })
    }

    pub fn set_string(&self, name: &str, value: &str) -> AXError {
        let v = cfstr(value);
        unsafe { AXUIElementSetAttributeValue(self.0, cfstr(name).as_concrete_TypeRef(), v.as_CFTypeRef()) }
    }

    pub fn set_bool(&self, name: &str, value: bool) -> AXError {
        let v = if value { CFBoolean::true_value() } else { CFBoolean::false_value() };
        unsafe { AXUIElementSetAttributeValue(self.0, cfstr(name).as_concrete_TypeRef(), v.as_CFTypeRef()) }
    }
}

fn axvalue_range(v: CFTypeRef) -> Option<CFRange> {
    let mut r = CFRange::default();
    let ok = unsafe { AXValueGetValue(v as AXValueRef, kAXValueCFRangeType, &mut r as *mut _ as *mut c_void) };
    ok.then_some(r)
}

fn axvalue_rect(v: CFTypeRef) -> Option<Rect> {
    let mut r = CGRect::default();
    let ok = unsafe { AXValueGetValue(v as AXValueRef, kAXValueCGRectType, &mut r as *mut _ as *mut c_void) };
    ok.then_some(Rect { x: r.origin.x, y: r.origin.y, w: r.size.width, h: r.size.height })
}

/// 一次读到的输入框上下文。
#[derive(Debug)]
pub struct Context {
    pub pid: i32,
    pub app: String,
    pub role: String,
    pub subrole: String,
    /// 光标前的文字（最多 `max_chars` 个 UTF-16 单元）
    pub before: String,
    /// 光标后面还有没有文字（光标不在末尾时，正式版可能要换一种显示方式）
    pub chars_after: isize,
    pub selection: CFRange,
    pub caret: Option<(Rect, CaretSource)>,
    /// AXTextInputMarkedRange：输入法组字区（拼音还没上屏的部分）。只有 NSTextView 一类的原生控件提供
    pub marked: Option<CFRange>,
    /// AXProtectedContent：有的应用用它标记敏感内容
    pub protected: bool,
    pub read_ms: f64,
}

/// 读焦点元素的上下文。失败返回 Err(描述)。
pub fn read_focused(max_chars: isize) -> Result<Context, String> {
    let t0 = Instant::now();
    let sys = Element::system_wide();
    let app = sys.element("AXFocusedApplication").ok_or("拿不到焦点应用（没有辅助功能权限？）")?;
    let app_name = app.string("AXTitle").unwrap_or_default();
    let el = app
        .element("AXFocusedUIElement")
        .or_else(|| sys.element("AXFocusedUIElement"))
        .ok_or_else(|| format!("{app_name}: 拿不到焦点元素"))?;
    let role = el.string("AXRole").unwrap_or_default();
    let subrole = el.string("AXSubrole").unwrap_or_default();
    let mut ctx = Context {
        pid: el.pid(),
        app: app_name,
        role,
        subrole,
        before: String::new(),
        chars_after: 0,
        selection: CFRange::default(),
        caret: None,
        marked: el.range("AXTextInputMarkedRange"),
        protected: el
            .attr("AXProtectedContent")
            .ok()
            .and_then(|v| v.downcast::<CFBoolean>())
            .map(bool::from)
            .unwrap_or(false),
        read_ms: 0.0,
    };
    if ctx.subrole == "AXSecureTextField" || ctx.role == "AXSecureTextField" || ctx.protected {
        // 密码框：不读值
        ctx.read_ms = t0.elapsed().as_secs_f64() * 1000.0;
        return Ok(ctx);
    }
    let sel = el.range("AXSelectedTextRange").ok_or_else(|| format!("{}: 没有 AXSelectedTextRange", ctx.role))?;
    ctx.selection = sel;
    let loc = sel.location;
    let start = (loc - max_chars).max(0);
    // 先用 AXStringForRange 只取光标前一段（长文档里比读整个 AXValue 快）；不支持就读 AXValue 再截
    ctx.before = match el.string_for_range(start, loc - start) {
        Some(s) => s,
        None => {
            let v = el.string("AXValue").unwrap_or_default();
            let u: Vec<u16> = v.encode_utf16().collect();
            let end = (loc as usize).min(u.len());
            ctx.chars_after = u.len() as isize - end as isize;
            String::from_utf16_lossy(&u[(start as usize).min(end)..end])
        }
    };
    if ctx.chars_after == 0 {
        if let Ok(n) = el.attr("AXNumberOfCharacters") {
            if let Some(n) = n.downcast::<core_foundation::number::CFNumber>().and_then(|n| n.to_i64()) {
                ctx.chars_after = n as isize - loc - sel.length;
            }
        }
    }
    let zero = el.bounds_for_range(loc, 0);
    let prev = if loc > 0 { el.bounds_for_range(loc - 1, 1) } else { None };
    let next = if loc == 0 { el.bounds_for_range(0, 1) } else { None };
    ctx.caret = pick_caret(zero, prev, next, el.frame());
    ctx.read_ms = t0.elapsed().as_secs_f64() * 1000.0;
    Ok(ctx)
}

/// 把文字写进焦点输入框：用 AX 设置 AXSelectedText（替换当前选区，选区为空就是在光标处插入）。
pub fn insert_via_ax(text: &str) -> Result<(), String> {
    let sys = Element::system_wide();
    let el = sys.element("AXFocusedUIElement").ok_or("拿不到焦点元素")?;
    let err = el.set_string("AXSelectedText", text);
    if err == kAXErrorSuccess {
        Ok(())
    } else {
        Err(format!("AXSelectedText 写入失败，错误码 {err}"))
    }
}

/// Chrome 和 Electron 默认不建完整的辅助功能树，要告诉它「有辅助技术在用」：
/// 先设 AXManualAccessibility（Electron 认）；被拒绝（Chrome 不认）再设 AXEnhancedUserInterface，
/// 后者会打开 Chrome 的完整辅助功能模式，但可能让窗口管理工具摆错窗口位置（见 README）。
/// 返回 (AXManualAccessibility 的结果, AXEnhancedUserInterface 的结果，没设就是 None)。
pub fn enable_web_accessibility(pid: i32) -> (AXError, Option<AXError>) {
    let app = Element::application(pid);
    let manual = app.set_bool("AXManualAccessibility", true);
    if manual == kAXErrorSuccess {
        (manual, None)
    } else {
        (manual, Some(app.set_bool("AXEnhancedUserInterface", true)))
    }
}

pub fn is_trusted() -> bool {
    unsafe { AXIsProcessTrusted() }
}

pub fn cfstring_from_ref(r: CFTypeRef) -> Option<String> {
    if r.is_null() || unsafe { CFGetTypeID(r) != CFStringGetTypeID() } {
        return None;
    }
    Some(unsafe { CFString::wrap_under_get_rule(r as CFStringRef) }.to_string())
}
