//! `GhostView` 的 Windows 实现：自己线程上不抢焦点、鼠标穿透、置顶的分层窗口。
//!
//! - 扩展样式 `WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_TOOLWINDOW`：
//!   逐像素透明、点击穿透、从不激活、置顶、不进任务栏和 Alt+Tab。显示用 `SWP_NOACTIVATE`，从不设前台。
//! - GDI 在 32 位 DIB 上用灰度抗锯齿写白字，按亮度算不透明度，填成预乘的灰色，`UpdateLayeredWindow`。
//! - 工作线程调 `show` / `hide` 只把内容放进槽里、`PostMessage`，不等。
//! - 坐标是物理像素（线程按每显示器 DPI 感知 v2），位置用 `geometry::ghost_origin` 夹进光标所在显示器的工作区。

use spext_core::autocomplete::assist::geometry::ghost_origin;
use spext_core::autocomplete::assist::{Ghost, GhostView, Rect};
use std::cell::RefCell;
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;
use windows::core::{w, BOOL, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, CreateFontW, DeleteDC, DeleteObject, DrawTextW,
    EnumDisplayMonitors, GetDC, GetMonitorInfoW, GetTextExtentPoint32W, ReleaseDC, SelectObject,
    SetBkMode, SetTextColor, AC_SRC_ALPHA, AC_SRC_OVER, ANTIALIASED_QUALITY, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_PITCH,
    DIB_RGB_COLORS, DT_NOPREFIX, DT_SINGLELINE, FW_NORMAL, HDC, HMONITOR, MONITORINFO,
    OUT_DEFAULT_PRECIS, TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, PostMessageW,
    PostQuitMessage, PostThreadMessageW, RegisterClassExW, SetWindowPos, ShowWindow,
    TranslateMessage, UpdateLayeredWindow, HTTRANSPARENT, HWND_TOPMOST, MA_NOACTIVATE, MSG,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SW_HIDE, SW_SHOWNOACTIVATE, ULW_ALPHA, WM_APP,
    WM_CLOSE, WM_DESTROY, WM_MOUSEACTIVATE, WM_NCHITTEST, WM_QUIT, WNDCLASSEXW, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

/// 窗口类名（测试按它找窗口）。
pub const CLASS: PCWSTR = w!("SpextAssistGhost");
const WM_RENDER: u32 = WM_APP + 0x61;
/// 灰字的颜色（50% 灰）和不透明度（85%），和 macOS 一样。
const GRAY: f64 = 128.0;
const OPACITY: f64 = 0.85;
/// 「估计位置」时的底色（淡灰）和它的不透明度。
const BG: f64 = 240.0;
const BG_OPACITY: f64 = 0.92;

type Slot = Arc<Mutex<Option<Ghost>>>;

thread_local! {
    static SLOT: RefCell<Option<Slot>> = const { RefCell::new(None) };
}

/// 最近一次画出来的位置和大小（测试用）。
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Placed {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

static LAST: Mutex<Option<Placed>> = Mutex::new(None);

pub struct WinGhost {
    slot: Slot,
    hwnd: isize,
    thread: Option<(JoinHandle<()>, u32)>,
}

impl Default for WinGhost {
    fn default() -> Self {
        Self::new()
    }
}

impl WinGhost {
    pub fn new() -> Self {
        let slot: Slot = Arc::new(Mutex::new(None));
        let (tx, rx) = channel();
        let slot2 = slot.clone();
        let handle = std::thread::Builder::new()
            .name("spext-ghost".into())
            .spawn(move || thread_main(slot2, tx))
            .ok();
        let (hwnd, tid) = rx.recv_timeout(Duration::from_secs(3)).unwrap_or((0, 0));
        Self {
            slot,
            hwnd,
            thread: handle.map(|h| (h, tid)),
        }
    }

    /// 窗口句柄（测试用；0 表示没建起来）。
    pub fn hwnd(&self) -> isize {
        self.hwnd
    }

    /// 最近一次画出来的位置（测试用）。
    pub fn last_placed() -> Option<Placed> {
        LAST.lock().ok().and_then(|g| *g)
    }

    fn poke(&self) {
        if self.hwnd != 0 {
            unsafe {
                let _ = PostMessageW(
                    Some(HWND(self.hwnd as *mut _)),
                    WM_RENDER,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        }
    }
}

impl GhostView for WinGhost {
    fn show(&mut self, ghost: &Ghost) {
        if let Ok(mut s) = self.slot.lock() {
            *s = Some(ghost.clone());
        }
        self.poke();
    }

    fn hide(&mut self) {
        if let Ok(mut s) = self.slot.lock() {
            *s = None;
        }
        self.poke();
    }
}

impl Drop for WinGhost {
    fn drop(&mut self) {
        if self.hwnd != 0 {
            unsafe {
                let _ = PostMessageW(
                    Some(HWND(self.hwnd as *mut _)),
                    WM_CLOSE,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        }
        if let Some((h, tid)) = self.thread.take() {
            if self.hwnd == 0 {
                unsafe {
                    let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
                }
            }
            let _ = h.join();
        }
    }
}

fn thread_main(slot: Slot, ready: std::sync::mpsc::Sender<(isize, u32)>) {
    crate::per_monitor_dpi_thread();
    let tid = unsafe { GetCurrentThreadId() };
    SLOT.with(|s| *s.borrow_mut() = Some(slot));
    let hwnd = unsafe {
        let hinst = GetModuleHandleW(None).ok();
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(wnd_proc),
            hInstance: hinst.map(|h| h.into()).unwrap_or_default(),
            lpszClassName: CLASS,
            ..Default::default()
        };
        // 同一个进程里第二次注册会失败（类已存在），无害
        RegisterClassExW(&wc);
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            CLASS,
            w!("SPEXT ghost"),
            WS_POPUP,
            0,
            0,
            1,
            1,
            None,
            None,
            hinst.map(|h| h.into()),
            None,
        )
    };
    let hwnd = match hwnd {
        Ok(h) => h,
        Err(e) => {
            log::warn!("spext assist: creating the ghost window failed: {e}");
            let _ = ready.send((0, tid));
            return;
        }
    };
    let _ = ready.send((hwnd.0 as isize, tid));
    let mut msg = MSG::default();
    unsafe {
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_RENDER => {
            let ghost = SLOT.with(|s| {
                s.borrow()
                    .as_ref()
                    .and_then(|slot| slot.lock().ok().and_then(|g| g.clone()))
            });
            let ok = std::panic::catch_unwind(|| match &ghost {
                Some(g) => render(hwnd, g),
                None => false,
            })
            .unwrap_or(false);
            if !ok {
                unsafe {
                    let _ = ShowWindow(hwnd, SW_HIDE);
                }
                if let Ok(mut l) = LAST.lock() {
                    *l = None;
                }
            }
            LRESULT(0)
        }
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        WM_CLOSE => {
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

unsafe extern "system" fn monitor_proc(mon: HMONITOR, _dc: HDC, _r: *mut RECT, lp: LPARAM) -> BOOL {
    let list = unsafe { &mut *(lp.0 as *mut Vec<Rect>) };
    let mut mi = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if unsafe { GetMonitorInfoW(mon, &mut mi) }.as_bool() {
        let r = mi.rcWork;
        list.push(Rect::new(
            f64::from(r.left),
            f64::from(r.top),
            f64::from(r.right - r.left),
            f64::from(r.bottom - r.top),
        ));
    }
    BOOL(1)
}

/// 各显示器的工作区（物理像素）。
pub fn screens() -> Vec<Rect> {
    let mut list: Vec<Rect> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(
            None,
            None,
            Some(monitor_proc),
            LPARAM(&mut list as *mut _ as isize),
        );
    }
    list
}

/// 一个像素：GDI 写的白字亮度 → 预乘的颜色和不透明度。
fn shade(lum: u8, bg: bool) -> [u8; 4] {
    let a_t = f64::from(lum) / 255.0 * OPACITY;
    let (a, c) = if bg {
        let a_b = BG_OPACITY * (1.0 - a_t);
        (a_t + a_b, GRAY * a_t + BG * a_b)
    } else {
        (a_t, GRAY * a_t)
    };
    let c = c.round().clamp(0.0, 255.0) as u8;
    [c, c, c, (a * 255.0).round().clamp(0.0, 255.0) as u8]
}

fn render(hwnd: HWND, g: &Ghost) -> bool {
    let text: String = g.text.replace(['\r', '\n'], " ");
    if text.trim().is_empty() {
        return false;
    }
    let wide: Vec<u16> = text.encode_utf16().collect();
    let px = g.font_size.round().clamp(8.0, 96.0) as i32;
    let inline = g.caret.source.inline();
    let pad_x = if inline { 1 } else { 6 };
    let pad_y = if inline { 0 } else { 3 };
    unsafe {
        let screen = GetDC(None);
        let mem = CreateCompatibleDC(Some(screen));
        let font = CreateFontW(
            -px,
            0,
            0,
            0,
            FW_NORMAL.0 as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            ANTIALIASED_QUALITY,
            DEFAULT_PITCH.0 as u32,
            w!("Microsoft YaHei UI"),
        );
        let old_font = SelectObject(mem, font.into());
        let mut ext = SIZE::default();
        let _ = GetTextExtentPoint32W(mem, &wide, &mut ext);
        let w = (ext.cx + 2 * pad_x).max(1);
        let h = (ext.cy + 2 * pad_y).max(1);
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
        let ok = match CreateDIBSection(Some(mem), &bmi, DIB_RGB_COLORS, &mut bits, None, 0) {
            Ok(bmp) if !bits.is_null() => {
                let old_bmp = SelectObject(mem, bmp.into());
                let px_count = (w * h) as usize;
                std::ptr::write_bytes(bits as *mut u8, 0, px_count * 4);
                SetBkMode(mem, TRANSPARENT);
                SetTextColor(mem, COLORREF(0x00FF_FFFF));
                let mut rc = RECT {
                    left: pad_x,
                    top: pad_y,
                    right: w - pad_x,
                    bottom: h - pad_y,
                };
                let mut buf = wide.clone();
                DrawTextW(mem, &mut buf, &mut rc, DT_SINGLELINE | DT_NOPREFIX);
                let pixels = std::slice::from_raw_parts_mut(bits as *mut [u8; 4], px_count);
                for p in pixels.iter_mut() {
                    let lum = p[0].max(p[1]).max(p[2]);
                    *p = shade(lum, !inline);
                }
                let (x, y) = ghost_origin(&g.caret, (f64::from(w), f64::from(h)), &screens());
                let pt = POINT {
                    x: x.round() as i32,
                    y: y.round() as i32,
                };
                let size = SIZE { cx: w, cy: h };
                let src = POINT { x: 0, y: 0 };
                let blend = BLENDFUNCTION {
                    BlendOp: AC_SRC_OVER as u8,
                    BlendFlags: 0,
                    SourceConstantAlpha: 255,
                    AlphaFormat: AC_SRC_ALPHA as u8,
                };
                let r = UpdateLayeredWindow(
                    hwnd,
                    Some(screen),
                    Some(&pt),
                    Some(&size),
                    Some(mem),
                    Some(&src),
                    COLORREF(0),
                    Some(&blend),
                    ULW_ALPHA,
                );
                SelectObject(mem, old_bmp);
                let _ = DeleteObject(bmp.into());
                if r.is_ok() {
                    let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                    let _ = SetWindowPos(
                        hwnd,
                        Some(HWND_TOPMOST),
                        0,
                        0,
                        0,
                        0,
                        SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
                    );
                    if let Ok(mut l) = LAST.lock() {
                        *l = Some(Placed {
                            x: pt.x,
                            y: pt.y,
                            w,
                            h,
                        });
                    }
                }
                r.is_ok()
            }
            _ => false,
        };
        SelectObject(mem, old_font);
        let _ = DeleteObject(font.into());
        let _ = DeleteDC(mem);
        ReleaseDC(None, screen);
        ok
    }
}
