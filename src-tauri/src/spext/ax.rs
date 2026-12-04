//! macOS 辅助功能接口（Handy 粘贴本来就要辅助功能权限，这里不需要新的权限）：
//!
//! - 读前台输入框光标前的文字（「修正上一句」判断能不能在原处替换，见 `fix.rs`）：[`focused`]；
//! - 联想补全（M3 工作包 2，见 `assist_mac.rs`）读输入框的全部信息：[`read_field`]——角色、光标前后的文字、
//!   选区、组字区、光标矩形、字体；以及给 Chrome / Electron 打开辅助功能树：[`set_app_flag`]。
//!
//! 除了 [`set_app_flag`]，都只读。有的应用不提供输入框的内容（读不到就返回 `None` / `Err`）。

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

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct CGPoint {
    x: f64,
    y: f64,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct CGSize {
    width: f64,
    height: f64,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct CGRect {
    origin: CGPoint,
    size: CGSize,
}

const K_CF_STRING_ENCODING_UTF8: u32 = 0x0800_0100;
const K_AX_VALUE_CG_POINT_TYPE: u32 = 1;
const K_AX_VALUE_CG_SIZE_TYPE: u32 = 2;
const K_AX_VALUE_CG_RECT_TYPE: u32 = 3;
const K_AX_VALUE_CF_RANGE_TYPE: u32 = 4;
const K_AX_ERROR_SUCCESS: i32 = 0;
const K_CF_NUMBER_FLOAT64_TYPE: isize = 6;
/// 读别的应用最多等多久（卡住的应用默认要等 6 秒）。
const AX_TIMEOUT: f32 = 0.25;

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
    fn AXValueCreate(the_type: u32, value_ptr: *const c_void) -> CFTypeRef;
    fn AXUIElementCopyParameterizedAttributeValue(
        element: AXUIElementRef,
        attribute: CFStringRef,
        parameter: CFTypeRef,
        value: *mut CFTypeRef,
    ) -> i32;
    fn AXUIElementSetAttributeValue(
        element: AXUIElementRef,
        attribute: CFStringRef,
        value: CFTypeRef,
    ) -> i32;
    fn AXUIElementIsAttributeSettable(
        element: AXUIElementRef,
        attribute: CFStringRef,
        settable: *mut u8,
    ) -> i32;
    fn AXUIElementCreateApplication(pid: i32) -> AXUIElementRef;
    fn AXIsProcessTrusted() -> u8;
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
    fn CFHash(cf: CFTypeRef) -> usize;
    fn CFBooleanGetTypeID() -> usize;
    fn CFBooleanGetValue(b: CFTypeRef) -> u8;
    fn CFNumberGetTypeID() -> usize;
    fn CFNumberGetValue(n: CFTypeRef, the_type: isize, value_ptr: *mut c_void) -> u8;
    fn CFDictionaryGetTypeID() -> usize;
    fn CFDictionaryGetValue(d: CFTypeRef, key: CFTypeRef) -> CFTypeRef;
    fn CFAttributedStringGetTypeID() -> usize;
    fn CFAttributedStringGetLength(s: CFTypeRef) -> isize;
    fn CFAttributedStringGetAttribute(
        s: CFTypeRef,
        loc: isize,
        attr_name: CFStringRef,
        effective_range: *mut CFRange,
    ) -> CFTypeRef;
    static kCFBooleanTrue: CFTypeRef;
    static kCFBooleanFalse: CFTypeRef;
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

// ---------------------------------------------------------------------------
// 联想补全（M3 工作包 2）：读输入框的全部信息
// ---------------------------------------------------------------------------

use spext_core::autocomplete::assist::{geometry, Field, FieldKind, Rect, Skip};

/// 有没有辅助功能权限（只查，不弹系统对话框）。
pub fn is_trusted() -> bool {
    // SAFETY: 无参数
    unsafe { AXIsProcessTrusted() != 0 }
}

fn system_wide() -> Option<Owned> {
    // SAFETY: 系统级元素，自己持有
    let sys = Owned(unsafe { AXUIElementCreateSystemWide() });
    if sys.0.is_null() {
        return None;
    }
    // SAFETY: sys 有效
    unsafe { AXUIElementSetMessagingTimeout(sys.0, AX_TIMEOUT) };
    Some(sys)
}

fn copy_param(el: AXUIElementRef, name: &str, param: CFTypeRef) -> Option<Owned> {
    let attr = cfstr(name);
    if attr.0.is_null() || el.is_null() || param.is_null() {
        return None;
    }
    let mut out: CFTypeRef = std::ptr::null();
    // SAFETY: 参数都有效，out 由调用方释放
    let err = unsafe { AXUIElementCopyParameterizedAttributeValue(el, attr.0, param, &mut out) };
    (err == K_AX_ERROR_SUCCESS && !out.is_null()).then_some(Owned(out))
}

fn range_param(location: isize, length: isize) -> Owned {
    let r = CFRange { location, length };
    // SAFETY: 指向栈上的 CFRange，AXValueCreate 复制一份
    Owned(unsafe {
        AXValueCreate(
            K_AX_VALUE_CF_RANGE_TYPE,
            &r as *const CFRange as *const c_void,
        )
    })
}

fn string_of(v: CFTypeRef) -> Option<String> {
    utf16_of(v).map(|u| String::from_utf16_lossy(&u))
}

/// 把一个 CFString（不归调用方所有的引用）转成 `String`；不是 CFString 返回 `None`。
pub(super) fn cf_string(v: *const c_void) -> Option<String> {
    if v.is_null() {
        return None;
    }
    string_of(v)
}

/// 释放一个 Create / Copy 得到的 CF 对象。
pub(super) fn cf_release(v: *const c_void) {
    if !v.is_null() {
        // SAFETY: 调用方保证是自己持有的引用
        unsafe { CFRelease(v) }
    }
}

fn string_attr(el: AXUIElementRef, name: &str) -> Option<String> {
    copy_attr(el, name).and_then(|v| string_of(v.0))
}

fn bool_of(v: CFTypeRef) -> Option<bool> {
    // SAFETY: 先确认类型
    unsafe {
        if CFGetTypeID(v) != CFBooleanGetTypeID() {
            return None;
        }
        Some(CFBooleanGetValue(v) != 0)
    }
}

fn number_of(v: CFTypeRef) -> Option<f64> {
    let mut out = 0f64;
    // SAFETY: 先确认类型
    unsafe {
        if v.is_null() || CFGetTypeID(v) != CFNumberGetTypeID() {
            return None;
        }
        (CFNumberGetValue(
            v,
            K_CF_NUMBER_FLOAT64_TYPE,
            &mut out as *mut f64 as *mut c_void,
        ) != 0)
            .then_some(out)
    }
}

fn ax_value<T: Default>(v: CFTypeRef, kind: u32) -> Option<T> {
    let mut out = T::default();
    // SAFETY: 先确认 AXValue 的类型和 T 对应
    unsafe {
        if AXValueGetType(v) != kind {
            return None;
        }
        (AXValueGetValue(v, kind, &mut out as *mut T as *mut c_void) != 0).then_some(out)
    }
}

fn rect_of(v: CFTypeRef) -> Option<Rect> {
    let r: CGRect = ax_value(v, K_AX_VALUE_CG_RECT_TYPE)?;
    Some(Rect::new(
        r.origin.x,
        r.origin.y,
        r.size.width,
        r.size.height,
    ))
}

fn string_for_range(el: AXUIElementRef, location: isize, length: isize) -> Option<String> {
    if length <= 0 {
        return Some(String::new());
    }
    let p = range_param(location, length);
    copy_param(el, "AXStringForRange", p.0).and_then(|v| string_of(v.0))
}

fn bounds_for_range(el: AXUIElementRef, location: isize, length: isize) -> Option<Rect> {
    if location < 0 {
        return None;
    }
    let p = range_param(location, length);
    copy_param(el, "AXBoundsForRange", p.0).and_then(|v| rect_of(v.0))
}

fn frame_of(el: AXUIElementRef) -> Option<Rect> {
    let pos: CGPoint = ax_value(copy_attr(el, "AXPosition")?.0, K_AX_VALUE_CG_POINT_TYPE)?;
    let size: CGSize = ax_value(copy_attr(el, "AXSize")?.0, K_AX_VALUE_CG_SIZE_TYPE)?;
    Some(Rect::new(pos.x, pos.y, size.width, size.height))
}

/// 光标前一个字的字号：`AXAttributedStringForRange` 里的 `AXFont` → `AXFontSize`。
fn font_size_at(el: AXUIElementRef, location: isize) -> Option<f64> {
    if location <= 0 {
        return None;
    }
    let p = range_param(location - 1, 1);
    let s = copy_param(el, "AXAttributedStringForRange", p.0)?;
    let key = cfstr("AXFont");
    let size_key = cfstr("AXFontSize");
    // SAFETY: 先确认类型；Get 得到的引用不归我们所有，不释放
    unsafe {
        if CFGetTypeID(s.0) != CFAttributedStringGetTypeID() || CFAttributedStringGetLength(s.0) < 1
        {
            return None;
        }
        let font = CFAttributedStringGetAttribute(s.0, 0, key.0, std::ptr::null_mut());
        if font.is_null() || CFGetTypeID(font) != CFDictionaryGetTypeID() {
            return None;
        }
        number_of(CFDictionaryGetValue(font, size_key.0))
    }
}

fn settable(el: AXUIElementRef, name: &str) -> bool {
    let attr = cfstr(name);
    let mut out = 0u8;
    // SAFETY: 参数都有效
    let err = unsafe { AXUIElementIsAttributeSettable(el, attr.0, &mut out) };
    err == K_AX_ERROR_SUCCESS && out != 0
}

const TEXT_ROLES: [&str; 4] = ["AXTextField", "AXTextArea", "AXComboBox", "AXSearchField"];
/// 光标后最多读多少（只用来判断「这一行后面还有没有字」）。
const MAX_AFTER: isize = 200;

/// 读焦点输入框（联想补全用）。`max_before` 是光标前最多读多少个 UTF-16 单元。
/// 密码框只报 `FieldKind::Password`，不读文字。`app` 由调用方填。
pub fn read_field(max_before: usize) -> Result<Field, Skip> {
    let t0 = std::time::Instant::now();
    let sys = system_wide().ok_or(Skip::NoFocus)?;
    let app = copy_attr(sys.0, "AXFocusedApplication").ok_or(Skip::NoFocus)?;
    let el = copy_attr(app.0, "AXFocusedUIElement")
        .or_else(|| copy_attr(sys.0, "AXFocusedUIElement"))
        .ok_or(Skip::NoFocus)?;
    let el = el.0;
    let role = string_attr(el, "AXRole").unwrap_or_default();
    let subrole = string_attr(el, "AXSubrole").unwrap_or_default();
    let protected = copy_attr(el, "AXProtectedContent")
        .and_then(|v| bool_of(v.0))
        .unwrap_or(false);
    let mut pid = 0;
    // SAFETY: el 是 AXUIElement
    unsafe { AXUIElementGetPid(el, &mut pid) };
    let mut field = Field {
        // SAFETY: el 有效
        field_id: (unsafe { CFHash(el) } as u64) ^ ((pid as u64) << 32),
        role: format!("{role}/{subrole}"),
        ..Default::default()
    };
    let elapsed = |t0: std::time::Instant| t0.elapsed().as_secs_f64() * 1000.0;
    if protected || subrole == "AXSecureTextField" || role == "AXSecureTextField" {
        // 密码框：什么都不读
        field.kind = FieldKind::Password;
        field.read_ms = elapsed(t0);
        return Ok(field);
    }
    let range = copy_attr(el, "AXSelectedTextRange").and_then(|v| range_of(v.0));
    let is_text = TEXT_ROLES.contains(&role.as_str())
        // 网页里的 contenteditable：角色是 AXGroup / AXWebArea 之类，但值可以改【推断，没在本机验证】
        || (range.is_some() && settable(el, "AXValue"));
    if !is_text {
        field.kind = FieldKind::Other;
        field.read_ms = elapsed(t0);
        return Ok(field);
    }
    field.kind = FieldKind::Text;
    let sel = range.ok_or(Skip::ReadFailed)?;
    if sel.location < 0 {
        return Err(Skip::ReadFailed);
    }
    field.selection_len = sel.length.max(0) as usize;
    let loc = sel.location;
    let total = copy_attr(el, "AXNumberOfCharacters").and_then(|v| number_of(v.0));
    let start = (loc - max_before as isize).max(0);
    let end_sel = loc + sel.length.max(0);
    // 先用 AXStringForRange 只取需要的一段（长文档里比读整个 AXValue 快）；不支持就读 AXValue 再切
    let before = string_for_range(el, start, loc - start);
    let after = total
        .map(|n| ((n as isize) - end_sel).clamp(0, MAX_AFTER))
        .and_then(|len| string_for_range(el, end_sel, len));
    let (before, after) = match (before, after) {
        (Some(b), Some(a)) => (b, a),
        (b, a) => {
            let all = copy_attr(el, "AXValue")
                .and_then(|v| utf16_of(v.0))
                .ok_or(Skip::ReadFailed)?;
            let lo = (start as usize).min(all.len());
            let hi = (loc as usize).min(all.len());
            let after_lo = (end_sel as usize).min(all.len());
            let after_hi = (after_lo + MAX_AFTER as usize).min(all.len());
            (
                b.unwrap_or_else(|| String::from_utf16_lossy(&all[lo..hi])),
                a.unwrap_or_else(|| String::from_utf16_lossy(&all[after_lo..after_hi])),
            )
        }
    };
    field.before = before;
    field.after_line = after.split('\n').next().unwrap_or("").to_string();
    field.marked = copy_attr(el, "AXTextInputMarkedRange")
        .and_then(|v| range_of(v.0))
        .map(|r| r.length > 0);
    let zero = bounds_for_range(el, loc, 0);
    let prev = if loc > 0 {
        bounds_for_range(el, loc - 1, 1)
    } else {
        None
    };
    let next = if loc == 0 && total.unwrap_or(0.0) > 0.0 {
        bounds_for_range(el, 0, 1)
    } else {
        None
    };
    field.caret = geometry::pick_caret(zero, prev, next, frame_of(el));
    field.font_size = font_size_at(el, loc);
    field.read_ms = elapsed(t0);
    Ok(field)
}

/// 给一个应用设一个布尔属性（`AXManualAccessibility` / `AXEnhancedUserInterface`）。返回是否成功。
pub fn set_app_flag(pid: i32, attr: &str, value: bool) -> bool {
    if pid <= 0 {
        return false;
    }
    // SAFETY: 应用元素，自己持有
    let app = Owned(unsafe { AXUIElementCreateApplication(pid) });
    if app.0.is_null() {
        return false;
    }
    let name = cfstr(attr);
    // SAFETY: 静态的 CFBoolean，不归我们所有
    let v = unsafe {
        if value {
            kCFBooleanTrue
        } else {
            kCFBooleanFalse
        }
    };
    // SAFETY: 参数都有效
    unsafe {
        AXUIElementSetMessagingTimeout(app.0, AX_TIMEOUT);
        AXUIElementSetAttributeValue(app.0, name.0, v) == K_AX_ERROR_SUCCESS
    }
}

// ---------------------------------------------------------------------------
// 文字翻译（M4）：读选区、把选区设成整个输入框
// ---------------------------------------------------------------------------

use spext_core::translate::selection::{Sel, Snapshot};

/// 读焦点控件的选区（文字翻译用）。`with_value`：同时读整个输入框的值和字数。
/// 没有辅助功能权限、没有焦点时为 `None`；密码框只报 `password`，不读文字。
pub fn read_selection(with_value: bool) -> Option<Snapshot> {
    let sys = system_wide()?;
    let app = copy_attr(sys.0, "AXFocusedApplication")?;
    let mut pid = 0;
    // SAFETY: app 是 AXUIElement
    if unsafe { AXUIElementGetPid(app.0, &mut pid) } != K_AX_ERROR_SUCCESS {
        return None;
    }
    let mut snap = Snapshot {
        app: Some(pid.to_string()),
        ..Snapshot::unknown()
    };
    let Some(el) = copy_attr(app.0, "AXFocusedUIElement") else {
        return Some(snap);
    };
    let el = el.0;
    // SAFETY: el 有效
    snap.field = Some(unsafe { CFHash(el) } as u64);
    let role = string_attr(el, "AXRole").unwrap_or_default();
    let subrole = string_attr(el, "AXSubrole").unwrap_or_default();
    let protected = copy_attr(el, "AXProtectedContent")
        .and_then(|v| bool_of(v.0))
        .unwrap_or(false);
    if protected || subrole == "AXSecureTextField" || role == "AXSecureTextField" {
        snap.password = true;
        return Some(snap);
    }
    let range = copy_attr(el, "AXSelectedTextRange").and_then(|v| range_of(v.0));
    let selected = copy_attr(el, "AXSelectedText").and_then(|v| string_of(v.0));
    let value_settable = settable(el, "AXValue");
    snap.editable = if TEXT_ROLES.contains(&role.as_str()) || value_settable {
        Some(true)
    } else if range.is_some() || selected.is_some() {
        // 有选区但值不能改：网页正文、PDF 之类
        Some(false)
    } else {
        None
    };
    snap.selection = match (range, selected) {
        (Some(r), sel) if r.location >= 0 && r.length > 0 => {
            let text = sel
                .filter(|s| s.encode_utf16().count() == r.length as usize)
                .or_else(|| string_for_range(el, r.location, r.length));
            match text {
                Some(text) => Sel::Text {
                    text,
                    start: Some(r.location as usize),
                },
                None => Sel::Unknown,
            }
        }
        (Some(r), _) if r.location >= 0 && r.length == 0 => Sel::Caret {
            at: Some(r.location as usize),
        },
        // 没有选区范围、只有选中的文字（有的网页控件）
        (None, Some(text)) if !text.is_empty() => Sel::Text { text, start: None },
        _ => Sel::Unknown,
    };
    if with_value {
        snap.value = copy_attr(el, "AXValue").and_then(|v| string_of(v.0));
        snap.reported_len = copy_attr(el, "AXNumberOfCharacters")
            .and_then(|v| number_of(v.0))
            .filter(|n| *n >= 0.0)
            .map(|n| n as usize);
    }
    Some(snap)
}

/// 把焦点输入框的选区设成全部（整框翻译用）。返回是否成功。
pub fn select_all() -> bool {
    let Some(sys) = system_wide() else {
        return false;
    };
    let Some(app) = copy_attr(sys.0, "AXFocusedApplication") else {
        return false;
    };
    let Some(el) = copy_attr(app.0, "AXFocusedUIElement") else {
        return false;
    };
    let Some(len) = copy_attr(el.0, "AXNumberOfCharacters").and_then(|v| number_of(v.0)) else {
        return false;
    };
    if !settable(el.0, "AXSelectedTextRange") {
        return false;
    }
    let range = range_param(0, len as isize);
    let attr = cfstr("AXSelectedTextRange");
    // SAFETY: 参数都有效
    unsafe { AXUIElementSetAttributeValue(el.0, attr.0, range.0) == K_AX_ERROR_SUCCESS }
}
