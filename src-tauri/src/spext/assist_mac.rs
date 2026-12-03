//! 联想补全的 macOS 实现（M3 工作包 2，设计见 docs/m3.md「工作包 2」）：`spext_core::autocomplete::assist`
//! 的四个 trait。
//!
//! - [`MacReader`]：读焦点输入框（`ax.rs` 的 [`super::ax::read_field`]）、前台应用、输入源（TIS，只能在主线程）、
//!   安全输入；按设置给 Electron / Chrome 打开辅助功能树；
//! - [`MacGhost`]：灰字悬浮窗（不抢焦点、鼠标穿透的 NSPanel），AppKit 只能在主线程，经 GCD 主队列异步操作；
//! - [`MacTap`]：CGEventTap（会话级、插在最前、主动过滤），在自己的线程跑 RunLoop。回调只调
//!   [`KeySink`]（几个原子操作和一次通道发送），出了 panic 一律放行；
//! - [`MacWriter`]：合成按键写入（每个事件带一段 Unicode，不经键盘布局）或临时换剪贴板 ⌘V（中文输入法时），
//!   退格回滚，重放被吞掉的键。自己合成的事件都带标记，拦截看到就放行。
//!
//! 权限：只要「辅助功能」（读别的应用的输入框、主动过滤的事件拦截、合成按键都只要它），见 docs/m3.md。
//! 这里不弹任何系统对话框；有没有权限由 `assist.rs` 用 `AXIsProcessTrusted`（只查）判断。

#![allow(non_upper_case_globals)]

use super::ax;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::MainThreadMarker;
use objc2_app_kit::{
    NSBackingStoreType, NSColor, NSFont, NSPanel, NSPasteboard, NSPasteboardItem,
    NSPasteboardWriting, NSRunningApplication, NSScreen, NSTextField, NSWindowCollectionBehavior,
    NSWindowStyleMask,
};
use objc2_foundation::{NSArray, NSData, NSPoint, NSRect, NSSize, NSString};
use spext_core::autocomplete::assist::control::Config;
use spext_core::autocomplete::assist::geometry::{self, Rect};
use spext_core::autocomplete::assist::keys::{Binding, Key, KeyEvent, Mods};
use spext_core::autocomplete::assist::policy::{self, InputSource, Skip};
use spext_core::autocomplete::assist::runner::KeySink;
use spext_core::autocomplete::assist::{
    AppInfo, ContextReader, Field, Ghost, GhostView, InsertMethod, KeyInterceptor, TextWriter,
};
use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::c_void;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicPtr, Ordering};
use std::sync::mpsc::sync_channel;
use std::thread::JoinHandle;
use std::time::Duration;

// ---------------------------------------------------------------------------
// FFI
// ---------------------------------------------------------------------------

type CGEventRef = *mut c_void;
type CFMachPortRef = *mut c_void;
type CFRunLoopRef = *mut c_void;
type CFRunLoopSourceRef = *mut c_void;
type CGEventTapCallBack = extern "C" fn(
    proxy: *mut c_void,
    etype: u32,
    event: CGEventRef,
    user: *mut c_void,
) -> CGEventRef;

const kCGHIDEventTap: u32 = 0;
const kCGSessionEventTap: u32 = 1;
const kCGHeadInsertEventTap: u32 = 0;
const kCGEventTapOptionDefault: u32 = 0;
const kCGEventLeftMouseDown: u32 = 1;
const kCGEventRightMouseDown: u32 = 3;
const kCGEventOtherMouseDown: u32 = 25;
const kCGEventKeyDown: u32 = 10;
const kCGEventKeyUp: u32 = 11;
const kCGEventTapDisabledByTimeout: u32 = 0xFFFF_FFFE;
const kCGEventTapDisabledByUserInput: u32 = 0xFFFF_FFFF;
const kCGKeyboardEventAutorepeat: u32 = 8;
const kCGKeyboardEventKeycode: u32 = 9;
const kCGEventSourceUnixProcessID: u32 = 41;
const kCGEventSourceUserData: u32 = 42;
const kCGEventFlagMaskShift: u64 = 0x0002_0000;
const kCGEventFlagMaskControl: u64 = 0x0004_0000;
const kCGEventFlagMaskAlternate: u64 = 0x0008_0000;
pub(super) const kCGEventFlagMaskCommand: u64 = 0x0010_0000;
const MODIFIER_FLAGS: u64 = kCGEventFlagMaskShift
    | kCGEventFlagMaskControl
    | kCGEventFlagMaskAlternate
    | kCGEventFlagMaskCommand;

/// 自己合成的按键带上这个标记（"SPEX"），拦截看到就放行，不当用户打字。
const SYNTHETIC_MARK: i64 = 0x5350_4558;
/// 每个 Unicode 事件最多带多少个 UTF-16 单元（系统的限制）。
const UNICODE_CHUNK: usize = 20;

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGEventTapCreate(
        tap: u32,
        place: u32,
        options: u32,
        events_of_interest: u64,
        callback: CGEventTapCallBack,
        user_info: *mut c_void,
    ) -> CFMachPortRef;
    fn CGEventTapEnable(tap: CFMachPortRef, enable: bool);
    fn CGEventGetIntegerValueField(e: CGEventRef, field: u32) -> i64;
    fn CGEventSetIntegerValueField(e: CGEventRef, field: u32, value: i64);
    fn CGEventGetFlags(e: CGEventRef) -> u64;
    fn CGEventSetFlags(e: CGEventRef, flags: u64);
    fn CGEventCreateKeyboardEvent(source: *mut c_void, keycode: u16, down: bool) -> CGEventRef;
    fn CGEventKeyboardSetUnicodeString(e: CGEventRef, len: usize, s: *const u16);
    fn CGEventKeyboardGetUnicodeString(
        e: CGEventRef,
        max_len: usize,
        actual_len: *mut usize,
        s: *mut u16,
    );
    fn CGEventPost(tap: u32, e: CGEventRef);
}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    fn CFMachPortCreateRunLoopSource(
        alloc: *const c_void,
        port: CFMachPortRef,
        order: isize,
    ) -> CFRunLoopSourceRef;
    fn CFMachPortInvalidate(port: CFMachPortRef);
    fn CFRunLoopGetCurrent() -> CFRunLoopRef;
    fn CFRunLoopAddSource(rl: CFRunLoopRef, source: CFRunLoopSourceRef, mode: *const c_void);
    fn CFRunLoopRemoveSource(rl: CFRunLoopRef, source: CFRunLoopSourceRef, mode: *const c_void);
    fn CFRunLoopRun();
    fn CFRunLoopStop(rl: CFRunLoopRef);
    static kCFRunLoopCommonModes: *const c_void;
}

#[link(name = "Carbon", kind = "framework")]
extern "C" {
    fn IsSecureEventInputEnabled() -> u8;
    fn TISCopyCurrentKeyboardInputSource() -> *const c_void;
    fn TISGetInputSourceProperty(src: *const c_void, key: *const c_void) -> *const c_void;
    static kTISPropertyInputSourceID: *const c_void;
    static kTISPropertyInputSourceType: *const c_void;
    static kTISPropertyInputModeID: *const c_void;
}

extern "C" {
    // libdispatch（libSystem 的一部分）。`dispatch_get_main_queue()` 是取这个符号的地址的宏。
    static _dispatch_main_q: u8;
    fn dispatch_async_f(
        queue: *const c_void,
        context: *mut c_void,
        work: extern "C" fn(*mut c_void),
    );
    fn pthread_main_np() -> i32;
}

// ---------------------------------------------------------------------------
// 主线程
// ---------------------------------------------------------------------------

type MainJob = Box<dyn FnOnce() + Send>;

extern "C" fn run_main_job(ctx: *mut c_void) {
    // SAFETY: ctx 是 async_main 里 Box::into_raw 出来的，只用一次
    let job = unsafe { Box::from_raw(ctx as *mut MainJob) };
    // extern "C" 里 panic 会直接中止进程：接住
    let _ = catch_unwind(AssertUnwindSafe(job));
}

/// 在主线程上异步执行（GCD 主队列，按提交顺序）。
fn async_main(f: impl FnOnce() + Send + 'static) {
    let job: Box<MainJob> = Box::new(Box::new(f));
    // SAFETY: 主队列是全局的；ctx 由 run_main_job 收回
    unsafe {
        dispatch_async_f(
            &_dispatch_main_q as *const u8 as *const c_void,
            Box::into_raw(job) as *mut c_void,
            run_main_job,
        )
    };
}

/// 在主线程上执行并等结果，最多等 `timeout`（主线程忙时放弃，返回 `None`；不用 dispatch_sync，
/// 免得主线程正在等我们的线程时互相等死）。
pub(super) fn on_main<R: Send + 'static>(
    timeout: Duration,
    f: impl FnOnce() -> R + Send + 'static,
) -> Option<R> {
    // SAFETY: 无参数
    if unsafe { pthread_main_np() } != 0 {
        return Some(f());
    }
    let (tx, rx) = sync_channel(1);
    async_main(move || {
        let _ = tx.send(f());
    });
    rx.recv_timeout(timeout).ok()
}

// ---------------------------------------------------------------------------
// 读上下文
// ---------------------------------------------------------------------------

/// 输入源（TIS 在新系统上要求主线程）。
fn current_input_source() -> Option<InputSource> {
    on_main(Duration::from_millis(200), || {
        // SAFETY: Copy 得到的输入源自己释放；Get 得到的属性不归我们所有
        unsafe {
            let src = TISCopyCurrentKeyboardInputSource();
            if src.is_null() {
                return InputSource::default();
            }
            let kind = ax::cf_string(TISGetInputSourceProperty(src, kTISPropertyInputSourceType))
                .unwrap_or_default();
            let id = ax::cf_string(TISGetInputSourceProperty(src, kTISPropertyInputModeID))
                .or_else(|| {
                    ax::cf_string(TISGetInputSourceProperty(src, kTISPropertyInputSourceID))
                })
                .unwrap_or_default();
            ax::cf_release(src);
            InputSource {
                cjk: policy::is_cjk_input_source(&kind, &id),
                id,
            }
        }
    })
}

/// 浏览器：Chrome 系要 `AXEnhancedUserInterface` 才给网页里的输入框完整的辅助功能树。
const CHROMIUM_BROWSERS: [&str; 7] = [
    "com.google.Chrome",
    "org.chromium.Chromium",
    "com.microsoft.edgemac",
    "com.brave.Browser",
    "com.vivaldi.Vivaldi",
    "company.thebrowser.Browser",
    "com.operasoftware.Opera",
];

const ELECTRON_FLAG: &str = "AXManualAccessibility";
const CHROME_FLAG: &str = "AXEnhancedUserInterface";

fn is_electron(pid: i32) -> bool {
    let Some(app) = NSRunningApplication::runningApplicationWithProcessIdentifier(pid) else {
        return false;
    };
    let Some(path) = app.bundleURL().and_then(|u| u.path()) else {
        return false;
    };
    std::path::Path::new(&path.to_string())
        .join("Contents/Frameworks/Electron Framework.framework")
        .exists()
}

pub struct MacReader {
    electron_ax: bool,
    chrome_ax: bool,
    last_pid: i32,
    /// 看过的应用：pid → 设过的属性（`None` 是不用设）
    flagged: HashMap<i32, Option<&'static str>>,
    ime: InputSource,
}

impl MacReader {
    pub fn new() -> Self {
        Self {
            electron_ax: true,
            chrome_ax: false,
            last_pid: 0,
            flagged: HashMap::new(),
            ime: InputSource::default(),
        }
    }

    /// 第一次在这个应用里读输入框之前，按设置打开它的辅助功能树。
    fn ensure_flag(&mut self, pid: i32, bundle: &str) {
        if pid <= 0 || self.flagged.contains_key(&pid) {
            return;
        }
        let flag = if CHROMIUM_BROWSERS.iter().any(|b| bundle.starts_with(b)) {
            self.chrome_ax.then_some(CHROME_FLAG)
        } else if is_electron(pid) {
            self.electron_ax.then_some(ELECTRON_FLAG)
        } else {
            None
        };
        let set = flag.filter(|f| ax::set_app_flag(pid, f, true));
        self.flagged.insert(pid, set);
    }

    /// 把设过的属性还原（关掉联想、改了设置、退出时）。
    fn restore_flags(&mut self, keep: impl Fn(&str) -> bool) {
        self.flagged.retain(|pid, flag| match flag {
            Some(f) if !keep(f) => {
                let _ = ax::set_app_flag(*pid, f, false);
                false
            }
            _ => true,
        });
    }
}

impl Default for MacReader {
    fn default() -> Self {
        Self::new()
    }
}

thread_local! {
    static BUNDLE_OF: RefCell<HashMap<i32, (String, String)>> = RefCell::new(HashMap::new());
}

impl ContextReader for MacReader {
    fn focused_app(&mut self) -> Option<AppInfo> {
        let pid = ax::frontmost_pid()?;
        self.last_pid = pid;
        let (id, name) = BUNDLE_OF.with(|m| {
            let mut m = m.borrow_mut();
            if m.len() > 256 {
                m.clear();
            }
            m.entry(pid)
                .or_insert_with(|| {
                    // NSRunningApplication 的属性可以在任何线程读
                    NSRunningApplication::runningApplicationWithProcessIdentifier(pid)
                        .map(|a| {
                            (
                                a.bundleIdentifier()
                                    .map(|s| s.to_string())
                                    .unwrap_or_default(),
                                a.localizedName().map(|s| s.to_string()).unwrap_or_default(),
                            )
                        })
                        .unwrap_or_default()
                })
                .clone()
        });
        Some(AppInfo {
            id,
            name,
            pid: pid as i64,
        })
    }

    fn read_field(&mut self, max_before: usize) -> Result<Field, Skip> {
        let pid = self.last_pid;
        let bundle = BUNDLE_OF.with(|m| m.borrow().get(&pid).map(|v| v.0.clone()));
        self.ensure_flag(pid, bundle.as_deref().unwrap_or(""));
        ax::read_field(max_before)
    }

    fn input_source(&mut self) -> InputSource {
        if let Some(src) = current_input_source() {
            self.ime = src;
        }
        self.ime.clone()
    }

    fn secure_input(&mut self) -> bool {
        // SAFETY: 无参数
        unsafe { IsSecureEventInputEnabled() != 0 }
    }

    fn configure(&mut self, cfg: &Config) {
        self.electron_ax = cfg.electron_ax;
        self.chrome_ax = cfg.chrome_ax;
        let (e, c) = (cfg.electron_ax, cfg.chrome_ax);
        self.restore_flags(|f| (f == ELECTRON_FLAG && e) || (f == CHROME_FLAG && c));
        // 关掉的选项以后再开时要重新设：忘掉没设过的应用
        self.flagged.retain(|_, f| f.is_some());
    }

    fn shutdown(&mut self) {
        self.restore_flags(|_| false);
    }
}

// ---------------------------------------------------------------------------
// 灰字悬浮窗
// ---------------------------------------------------------------------------

/// kCGStatusWindowLevel：高于普通窗口和浮动面板，低于菜单和系统提示。
const STATUS_WINDOW_LEVEL: isize = 25;

struct Panel {
    panel: Retained<NSPanel>,
    label: Retained<NSTextField>,
}

thread_local! {
    // 只在主线程上用
    static PANEL: RefCell<Option<Panel>> = const { RefCell::new(None) };
}

fn make_panel(mtm: MainThreadMarker) -> Panel {
    let rect = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(10.0, 10.0));
    let panel = NSPanel::initWithContentRect_styleMask_backing_defer(
        mtm.alloc::<NSPanel>(),
        rect,
        // 无边框 + 不激活：显示不会让我们变成前台应用，输入框保持焦点
        NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel,
        NSBackingStoreType::Buffered,
        false,
    );
    // SAFETY: 主线程
    unsafe {
        panel.setReleasedWhenClosed(false);
    }
    panel.setOpaque(false);
    panel.setBackgroundColor(Some(&NSColor::clearColor()));
    panel.setHasShadow(false);
    panel.setIgnoresMouseEvents(true);
    // 顺序要紧：setFloatingPanel(true) 会把 level 改回 NSFloatingWindowLevel(3)，所以先设它再设 level
    panel.setFloatingPanel(true);
    panel.setLevel(STATUS_WINDOW_LEVEL);
    panel.setHidesOnDeactivate(false);
    panel.setBecomesKeyOnlyIfNeeded(true);
    panel.setCollectionBehavior(
        NSWindowCollectionBehavior::CanJoinAllSpaces
            | NSWindowCollectionBehavior::FullScreenAuxiliary
            | NSWindowCollectionBehavior::Stationary
            | NSWindowCollectionBehavior::IgnoresCycle,
    );
    let label = NSTextField::labelWithString(&NSString::from_str(""), mtm);
    label.setDrawsBackground(false);
    label.setBezeled(false);
    label.setEditable(false);
    label.setSelectable(false);
    panel.setContentView(Some(&label));
    Panel { panel, label }
}

/// 各屏幕的可见区域（左上原点的屏幕坐标）和主屏高度。
fn screens(mtm: MainThreadMarker) -> (Vec<Rect>, f64) {
    let all = NSScreen::screens(mtm);
    let primary_h = all
        .firstObject()
        .map(|s| s.frame().size.height)
        .unwrap_or(0.0);
    let rects = all
        .iter()
        .map(|s| {
            let f = s.visibleFrame();
            geometry::from_bottom_left(
                Rect::new(f.origin.x, f.origin.y, f.size.width, f.size.height),
                primary_h,
            )
        })
        .collect();
    (rects, primary_h)
}

fn show_on_main(g: Ghost) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    PANEL.with(|p| {
        let mut p = p.borrow_mut();
        let p = p.get_or_insert_with(|| make_panel(mtm));
        let inline = g.caret.source.inline();
        p.label
            .setFont(Some(&NSFont::systemFontOfSize(g.font_size)));
        p.label
            .setTextColor(Some(&NSColor::colorWithWhite_alpha(0.5, 0.85)));
        // 位置是估计的：不贴着光标画，在输入框下面放一个带底色的小条
        p.label.setDrawsBackground(!inline);
        if !inline {
            p.label
                .setBackgroundColor(Some(&NSColor::colorWithWhite_alpha(0.5, 0.15)));
        }
        p.label.setStringValue(&NSString::from_str(&g.text));
        p.label.sizeToFit();
        let fit = p.label.frame().size;
        let size = (fit.width + 2.0, fit.height);
        let (screens, primary_h) = screens(mtm);
        let (x, top) = geometry::ghost_origin(&g.caret, size, &screens);
        let (x, y) = geometry::to_bottom_left(x, top, size.1, primary_h);
        let frame = NSRect::new(NSPoint::new(x, y), NSSize::new(size.0, size.1));
        p.panel.setFrame_display(frame, true);
        // 不激活我们的应用也能显示在最前；不 makeKey，焦点留在原输入框
        p.panel.orderFrontRegardless();
    });
}

fn hide_on_main() {
    PANEL.with(|p| {
        if let Some(p) = p.borrow().as_ref() {
            p.panel.orderOut(None);
        }
    });
}

pub struct MacGhost;

impl GhostView for MacGhost {
    fn show(&mut self, ghost: &Ghost) {
        let g = ghost.clone();
        async_main(move || show_on_main(g));
    }

    fn hide(&mut self) {
        async_main(hide_on_main);
    }
}

/// 灰字窗口的自检结果。
#[derive(Debug, Clone, PartialEq)]
pub struct GhostCheck {
    pub visible: bool,
    pub key_window: bool,
    pub ignores_mouse: bool,
    pub level: isize,
    /// 窗口左下角和大小（AppKit 坐标）
    pub frame: (f64, f64, f64, f64),
    pub visible_after_hide: bool,
}

/// 自检（`examples/ghost_check.rs` 调）：在主线程上建灰字窗口、显示、量一下、收起。不需要任何权限，
/// 不碰键盘。必须在主线程调（否则返回 `None`）。
#[doc(hidden)]
pub fn ghost_selftest(g: &Ghost) -> Option<GhostCheck> {
    MainThreadMarker::new()?;
    show_on_main(g.clone());
    let mut out = PANEL.with(|p| {
        let p = p.borrow();
        let p = p.as_ref()?;
        let f = p.panel.frame();
        Some(GhostCheck {
            visible: p.panel.isVisible(),
            key_window: p.panel.isKeyWindow(),
            ignores_mouse: p.panel.ignoresMouseEvents(),
            level: p.panel.level(),
            frame: (f.origin.x, f.origin.y, f.size.width, f.size.height),
            visible_after_hide: true,
        })
    })?;
    hide_on_main();
    out.visible_after_hide =
        PANEL.with(|p| p.borrow().as_ref().is_some_and(|p| p.panel.isVisible()));
    Some(out)
}

// ---------------------------------------------------------------------------
// 按键拦截
// ---------------------------------------------------------------------------

struct TapCtx {
    sink: KeySink,
    tap: AtomicPtr<c_void>,
    own_pid: i64,
}

/// mac 的键码 → 键。
fn key_of(code: i64, text: Option<char>) -> Key {
    match code {
        48 => Key::Tab,
        36 | 76 => Key::Return,
        53 => Key::Escape,
        51 => Key::Backspace,
        117 => Key::ForwardDelete,
        49 => Key::Space,
        123 => Key::Left,
        124 => Key::Right,
        125 => Key::Down,
        126 => Key::Up,
        115 => Key::Home,
        119 => Key::End,
        116 => Key::PageUp,
        121 => Key::PageDown,
        _ => match text {
            Some(c) if c.is_alphabetic() => Key::Letter,
            Some(c) if c.is_numeric() => Key::Digit,
            Some(c) if !c.is_control() && !c.is_whitespace() => Key::Punct,
            _ => Key::Other,
        },
    }
}

fn mods_of(flags: u64) -> Mods {
    Mods {
        cmd: flags & kCGEventFlagMaskCommand != 0,
        ctrl: flags & kCGEventFlagMaskControl != 0,
        alt: flags & kCGEventFlagMaskAlternate != 0,
        shift: flags & kCGEventFlagMaskShift != 0,
    }
}

/// 回调里的全部工作。返回 `true` 表示吞掉。
fn on_event(ctx: &TapCtx, etype: u32, event: CGEventRef) -> bool {
    if etype == kCGEventTapDisabledByTimeout || etype == kCGEventTapDisabledByUserInput {
        // 系统嫌回调慢、或者用户在输安全内容时会停掉拦截：重新打开，并忘掉吞过的键（可能漏了抬起）
        let tap = ctx.tap.load(Ordering::SeqCst);
        if !tap.is_null() {
            // SAFETY: tap 在拦截线程退出前一直有效
            unsafe { CGEventTapEnable(tap, true) };
        }
        ctx.sink.reenabled();
        return false;
    }
    if event.is_null() {
        return false;
    }
    match etype {
        kCGEventKeyDown | kCGEventKeyUp => {
            // SAFETY: event 是系统给的有效事件
            let (code, mark, src_pid, flags, repeat) = unsafe {
                (
                    CGEventGetIntegerValueField(event, kCGKeyboardEventKeycode),
                    CGEventGetIntegerValueField(event, kCGEventSourceUserData),
                    CGEventGetIntegerValueField(event, kCGEventSourceUnixProcessID),
                    CGEventGetFlags(event),
                    CGEventGetIntegerValueField(event, kCGKeyboardEventAutorepeat) != 0,
                )
            };
            // 自己合成的（写入的字、重放的键、Handy 的粘贴）：不当用户输入
            let synthetic = mark == SYNTHETIC_MARK || (src_pid != 0 && src_pid == ctx.own_pid);
            if etype == kCGEventKeyUp {
                return !synthetic && ctx.sink.key_up(code as u32);
            }
            let mut buf = [0u16; 4];
            let mut len = 0usize;
            // SAFETY: buf 够 4 个单元
            unsafe {
                CGEventKeyboardGetUnicodeString(event, buf.len(), &mut len, buf.as_mut_ptr())
            };
            let text = char::decode_utf16(buf[..len.min(buf.len())].iter().copied())
                .next()
                .and_then(|r| r.ok());
            let ev = KeyEvent {
                key: key_of(code, text),
                code: code as u32,
                mods: mods_of(flags),
                repeat,
                text,
                synthetic,
            };
            ctx.sink.key_down(&ev)
        }
        kCGEventLeftMouseDown | kCGEventRightMouseDown | kCGEventOtherMouseDown => {
            ctx.sink.mouse_down();
            false
        }
        _ => false,
    }
}

extern "C" fn tap_callback(
    _proxy: *mut c_void,
    etype: u32,
    event: CGEventRef,
    user: *mut c_void,
) -> CGEventRef {
    if user.is_null() {
        return event;
    }
    // SAFETY: user 是 MacTap::start 里留下的 TapCtx，拦截线程退出后才释放
    let ctx = unsafe { &*(user as *const TapCtx) };
    // 出了任何意外都放行（extern "C" 里 panic 会中止进程）
    match catch_unwind(AssertUnwindSafe(|| on_event(ctx, etype, event))) {
        Ok(true) => std::ptr::null_mut(),
        _ => event,
    }
}

struct Running {
    thread: JoinHandle<()>,
    run_loop: usize,
    ctx: usize,
}

pub struct MacTap {
    own_pid: i64,
    running: Option<Running>,
}

impl MacTap {
    pub fn new(own_pid: i64) -> Self {
        Self {
            own_pid,
            running: None,
        }
    }
}

impl KeyInterceptor for MacTap {
    fn start(&mut self, sink: KeySink) -> Result<(), String> {
        self.stop();
        let ctx = Box::into_raw(Box::new(TapCtx {
            sink,
            tap: AtomicPtr::new(std::ptr::null_mut()),
            own_pid: self.own_pid,
        })) as usize;
        let (ok_tx, ok_rx) = sync_channel::<Result<usize, String>>(1);
        let thread = std::thread::Builder::new()
            .name("spext-assist-tap".into())
            .spawn(move || {
                let mask: u64 = (1 << kCGEventKeyDown)
                    | (1 << kCGEventKeyUp)
                    | (1 << kCGEventLeftMouseDown)
                    | (1 << kCGEventRightMouseDown)
                    | (1 << kCGEventOtherMouseDown);
                // SAFETY: 回调和 ctx 在这个线程退出前都有效
                let tap = unsafe {
                    CGEventTapCreate(
                        kCGSessionEventTap,
                        kCGHeadInsertEventTap,
                        kCGEventTapOptionDefault,
                        mask,
                        tap_callback,
                        ctx as *mut c_void,
                    )
                };
                if tap.is_null() {
                    let _ = ok_tx.send(Err("CGEventTapCreate failed".into()));
                    return;
                }
                // SAFETY: ctx 有效
                unsafe { (*(ctx as *const TapCtx)).tap.store(tap, Ordering::SeqCst) };
                // SAFETY: 都是这个线程自己的 RunLoop 和刚建的端口
                unsafe {
                    let src = CFMachPortCreateRunLoopSource(std::ptr::null(), tap, 0);
                    let rl = CFRunLoopGetCurrent();
                    CFRunLoopAddSource(rl, src, kCFRunLoopCommonModes);
                    CGEventTapEnable(tap, true);
                    let _ = ok_tx.send(Ok(rl as usize));
                    CFRunLoopRun();
                    // 停下来了：拆掉拦截
                    CGEventTapEnable(tap, false);
                    (*(ctx as *const TapCtx))
                        .tap
                        .store(std::ptr::null_mut(), Ordering::SeqCst);
                    CFRunLoopRemoveSource(rl, src, kCFRunLoopCommonModes);
                    CFMachPortInvalidate(tap);
                    ax::cf_release(src as *const c_void);
                    ax::cf_release(tap as *const c_void);
                }
            })
            .map_err(|e| e.to_string());
        let thread = match thread {
            Ok(t) => t,
            Err(e) => {
                // SAFETY: 线程没起来，ctx 没人用
                drop(unsafe { Box::from_raw(ctx as *mut TapCtx) });
                return Err(e);
            }
        };
        match ok_rx.recv_timeout(Duration::from_secs(3)) {
            Ok(Ok(run_loop)) => {
                self.running = Some(Running {
                    thread,
                    run_loop,
                    ctx,
                });
                Ok(())
            }
            Ok(Err(e)) => {
                let _ = thread.join();
                // SAFETY: 线程已经退出
                drop(unsafe { Box::from_raw(ctx as *mut TapCtx) });
                Err(e)
            }
            // 线程卡住了：ctx 留着（泄漏一点内存，好过释放后被回调用到）
            Err(_) => Err("event tap did not start".into()),
        }
    }

    fn stop(&mut self) {
        let Some(r) = self.running.take() else {
            return;
        };
        // SAFETY: run_loop 是拦截线程的 RunLoop，线程还在跑；CFRunLoopStop 可以跨线程调
        unsafe { CFRunLoopStop(r.run_loop as CFRunLoopRef) };
        if r.thread.join().is_ok() {
            // SAFETY: 拦截已经拆掉，回调不会再用 ctx
            drop(unsafe { Box::from_raw(r.ctx as *mut TapCtx) });
        }
    }
}

impl Drop for MacTap {
    fn drop(&mut self) {
        self.stop();
    }
}

// ---------------------------------------------------------------------------
// 写入
// ---------------------------------------------------------------------------

fn post_key(code: u16, down: bool, flags: Option<u64>, text: Option<&[u16]>) -> Result<(), String> {
    // SAFETY: 建的事件自己释放
    unsafe {
        let e = CGEventCreateKeyboardEvent(std::ptr::null_mut(), code, down);
        if e.is_null() {
            return Err("CGEventCreateKeyboardEvent failed".into());
        }
        let base = CGEventGetFlags(e) & !MODIFIER_FLAGS;
        // 用户可能还按着 ⌥（⌥→ 按词接受）：写入的字不带任何修饰键
        CGEventSetFlags(e, base | flags.unwrap_or(0));
        if let Some(t) = text {
            CGEventKeyboardSetUnicodeString(e, t.len(), t.as_ptr());
        }
        CGEventSetIntegerValueField(e, kCGEventSourceUserData, SYNTHETIC_MARK);
        CGEventPost(kCGHIDEventTap, e);
        ax::cf_release(e as *const c_void);
    }
    Ok(())
}

pub(super) fn tap_key(code: u16, flags: u64) -> Result<(), String> {
    post_key(code, true, Some(flags), None)?;
    post_key(code, false, Some(flags), None)
}

/// 按字切成每段不超过 [`UNICODE_CHUNK`] 个 UTF-16 单元（不切开代理对）。
fn unicode_chunks(text: &str) -> Vec<Vec<u16>> {
    let mut out: Vec<Vec<u16>> = Vec::new();
    let mut cur: Vec<u16> = Vec::new();
    for c in text.chars() {
        let mut buf = [0u16; 2];
        let u = c.encode_utf16(&mut buf);
        if cur.len() + u.len() > UNICODE_CHUNK {
            out.push(std::mem::take(&mut cur));
        }
        cur.extend_from_slice(u);
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn insert_keys(text: &str) -> Result<(), String> {
    for chunk in unicode_chunks(text) {
        post_key(0, true, None, Some(&chunk))?;
        post_key(0, false, None, Some(&chunk))?;
        std::thread::sleep(Duration::from_millis(4));
    }
    Ok(())
}

/// 剪贴板原来的内容（每一项的每种类型的数据）。
pub(super) type Saved = Vec<Vec<(String, Vec<u8>)>>;

const CONCEALED_TYPES: [&str; 2] = [
    "org.nspasteboard.TransientType",
    "org.nspasteboard.ConcealedType",
];

fn items_of(pb: &NSPasteboard) -> Saved {
    pb.pasteboardItems()
        .map(|items| {
            items
                .iter()
                .map(|item| {
                    item.types()
                        .iter()
                        .filter_map(|t| item.dataForType(&t).map(|d| (t.to_string(), d.to_vec())))
                        .collect()
                })
                .collect()
        })
        .unwrap_or_default()
}

/// 剪贴板现在的内容和 changeCount（文字翻译模拟 ⌘C 前存下，读完还原）。
pub(super) fn snapshot_clipboard() -> Option<(Saved, isize)> {
    on_main(Duration::from_millis(500), || {
        let pb = NSPasteboard::generalPasteboard();
        (items_of(&pb), pb.changeCount())
    })
}

/// 剪贴板里的文字和 changeCount。
pub(super) fn clipboard_text() -> Option<(Option<String>, isize)> {
    on_main(Duration::from_millis(500), || {
        let pb = NSPasteboard::generalPasteboard();
        // SAFETY: NSPasteboardTypeString 是框架里的只读常量
        let text = pb
            .stringForType(unsafe { objc2_app_kit::NSPasteboardTypeString })
            .map(|s| s.to_string());
        (text, pb.changeCount())
    })
}

/// 把文字放进剪贴板（给用户自己粘贴，不标成临时内容）。
pub(super) fn set_clipboard_text(text: String) -> bool {
    on_main(Duration::from_millis(500), move || {
        let pb = NSPasteboard::generalPasteboard();
        pb.clearContents();
        // SAFETY: 同上
        pb.setString_forType(&NSString::from_str(&text), unsafe {
            objc2_app_kit::NSPasteboardTypeString
        })
    })
    .unwrap_or(false)
}

/// 存下剪贴板、换成 `text`。返回 `(原来的内容, 换完后的 changeCount)`。
fn swap_clipboard(text: String) -> Option<(Saved, isize)> {
    on_main(Duration::from_millis(500), move || {
        let pb = NSPasteboard::generalPasteboard();
        let saved = items_of(&pb);
        pb.clearContents();
        let ok = pb.setString_forType(
            &NSString::from_str(&text),
            &NSString::from_str("public.utf8-plain-text"),
        );
        // 让剪贴板管理器（Maccy 之类）不记这一次
        for t in CONCEALED_TYPES {
            let _ = pb.setData_forType(Some(&NSData::new()), &NSString::from_str(t));
        }
        ok.then(|| (saved, pb.changeCount()))
    })
    .flatten()
}

/// 还原剪贴板。用户在这期间自己复制过（changeCount 变了）就不动。
pub(super) fn restore_clipboard(saved: Saved, change_count: isize) {
    let _ = on_main(Duration::from_millis(500), move || {
        let pb = NSPasteboard::generalPasteboard();
        if pb.changeCount() != change_count {
            return;
        }
        pb.clearContents();
        if saved.is_empty() {
            return;
        }
        let items: Vec<Retained<ProtocolObject<dyn NSPasteboardWriting>>> = saved
            .iter()
            .map(|types| {
                let item = NSPasteboardItem::new();
                for (t, d) in types {
                    let _ = item.setData_forType(&NSData::with_bytes(d), &NSString::from_str(t));
                }
                ProtocolObject::from_retained(item)
            })
            .collect();
        let _ = pb.writeObjects(&NSArray::from_retained_slice(&items));
    });
}

pub(super) fn insert_paste(text: &str) -> Result<(), String> {
    let (saved, count) = swap_clipboard(text.to_string()).ok_or("clipboard unavailable")?;
    let r = tap_key(9, kCGEventFlagMaskCommand); // kVK_ANSI_V
                                                 // 应用处理 ⌘V 时才去读剪贴板：等一会儿再还原
    std::thread::sleep(Duration::from_millis(250));
    restore_clipboard(saved, count);
    r
}

pub struct MacWriter;

impl TextWriter for MacWriter {
    fn insert(&mut self, text: &str, method: InsertMethod) -> Result<(), String> {
        match method {
            InsertMethod::Keys => insert_keys(text),
            InsertMethod::Paste => insert_paste(text),
        }
    }

    fn delete_backward(&mut self, chars: usize) -> Result<(), String> {
        for _ in 0..chars {
            tap_key(51, 0)?; // kVK_Delete
        }
        Ok(())
    }

    fn press(&mut self, key: Binding) -> Result<(), String> {
        match key {
            Binding::Tab => tap_key(48, 0),
            Binding::RightArrow => tap_key(124, 0),
            Binding::AltRight => tap_key(124, kCGEventFlagMaskAlternate),
            Binding::CmdRight => tap_key(124, kCGEventFlagMaskCommand),
            Binding::Off => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keycodes() {
        assert_eq!(key_of(48, Some('\t')), Key::Tab);
        assert_eq!(key_of(124, None), Key::Right);
        assert_eq!(key_of(0, Some('a')), Key::Letter);
        assert_eq!(key_of(18, Some('1')), Key::Digit);
        assert_eq!(key_of(43, Some(',')), Key::Punct);
        assert_eq!(key_of(43, Some('，')), Key::Punct);
        assert_eq!(key_of(999, None), Key::Other);
        let m = mods_of(kCGEventFlagMaskAlternate | 0x0080_0000);
        assert!(m.alt && !m.cmd && !m.ctrl && !m.shift);
    }

    #[test]
    fn chunks_never_split_surrogates() {
        let text = "😀".repeat(15);
        let chunks = unicode_chunks(&text);
        assert!(chunks
            .iter()
            .all(|c| c.len() <= UNICODE_CHUNK && c.len() % 2 == 0));
        let back: String = chunks
            .iter()
            .map(|c| String::from_utf16(c).unwrap())
            .collect();
        assert_eq!(back, text);
        assert_eq!(unicode_chunks("").len(), 0);
        assert_eq!(unicode_chunks(&"字".repeat(41)).len(), 3);
    }
}
