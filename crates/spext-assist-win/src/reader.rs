//! `ContextReader` 的 Windows 实现：前台应用、焦点输入框（UIA）、输入法。

use crate::ime;
use crate::keymap;
use crate::process::{self, Cache};
use crate::uia::{Fail, Uia};
use spext_core::autocomplete::assist::geometry::{self, pick_caret};
use spext_core::autocomplete::assist::{
    AppInfo, Caret, CaretSource, ContextReader, Field, FieldKind, InputSource, Rect, Skip,
};
use std::time::Instant;
use windows::Win32::Foundation::{POINT, RECT};
use windows::Win32::Graphics::Gdi::{ClientToScreen, MonitorFromPoint, MONITOR_DEFAULTTONEAREST};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::{GetGUIThreadInfo, GUITHREADINFO};

pub struct WinReader {
    uia: Uia,
    cache: Cache,
}

impl Default for WinReader {
    fn default() -> Self {
        Self::new()
    }
}

impl WinReader {
    pub fn new() -> Self {
        Self {
            uia: Uia::new(),
            cache: Cache::default(),
        }
    }
}

/// 系统光标（`GetGUIThreadInfo`）：只对用系统光标的 Win32 程序有效。屏幕坐标。
fn system_caret(tid: u32) -> Option<Rect> {
    unsafe {
        let mut gi = GUITHREADINFO {
            cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
            ..Default::default()
        };
        GetGUIThreadInfo(tid, &mut gi).ok()?;
        if gi.hwndCaret.is_invalid() {
            return None;
        }
        let RECT {
            left,
            top,
            right,
            bottom,
        } = gi.rcCaret;
        let mut pt = POINT { x: left, y: top };
        if !ClientToScreen(gi.hwndCaret, &mut pt).as_bool() {
            return None;
        }
        let r = Rect::new(
            f64::from(pt.x),
            f64::from(pt.y),
            f64::from((right - left).max(0)),
            f64::from(bottom - top),
        );
        geometry::usable(&r).then_some(r)
    }
}

/// 某一点所在显示器的 DPI（96 是 100%）。
pub fn dpi_at(x: f64, y: f64) -> u32 {
    unsafe {
        let mon = MonitorFromPoint(
            POINT {
                x: x as i32,
                y: y as i32,
            },
            MONITOR_DEFAULTTONEAREST,
        );
        let (mut dx, mut dy) = (96u32, 96u32);
        if GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy).is_ok() {
            dx
        } else {
            96
        }
    }
}

impl ContextReader for WinReader {
    fn focused_app(&mut self) -> Option<AppInfo> {
        let fg = process::foreground()?;
        let (id, name, _) = self.cache.get(fg.pid);
        Some(AppInfo {
            id,
            name,
            pid: i64::from(fg.pid),
        })
    }

    fn read_field(&mut self, max_before: usize) -> Result<Field, Skip> {
        let t0 = Instant::now();
        let fg = process::foreground().ok_or(Skip::NoFocus)?;
        let (_, _, higher) = self.cache.get(fg.pid);
        if higher {
            // 管理员窗口：普通权限的进程读不到、拦不到、写不进（UIPI），连试都不试
            return Err(Skip::Elevated);
        }
        let raw = self.uia.read(max_before).map_err(|f| match f {
            Fail::NoFocus => Skip::NoFocus,
            Fail::Failed => Skip::ReadFailed,
        })?;
        let mut field = Field {
            field_id: raw.field_id,
            kind: raw.kind,
            role: raw.role,
            ..Field::default()
        };
        if raw.kind != FieldKind::Text {
            field.read_ms = t0.elapsed().as_secs_f64() * 1000.0;
            return Ok(field);
        }
        field.before = raw.before;
        field.after_line = raw.after;
        field.selection_len = raw.selection_len;
        let sys = system_caret(fg.tid);
        field.caret = if raw.value_only {
            // 光标位置是猜的（末尾）：有系统光标就用它，否则只给估计位置
            match sys {
                Some(r) => Some(Caret {
                    rect: Rect { w: 0.0, ..r },
                    source: CaretSource::Exact,
                }),
                None => pick_caret(None, None, None, raw.field),
            }
        } else {
            pick_caret(raw.zero.or(sys), raw.prev, raw.next, raw.field)
        };
        // 组字：TextEdit pattern 或输入法候选窗说「正在组字」才算数；说「没有」不算证据（交给按键推断）
        let composing = raw.composing == Some(true) || ime::candidates_visible(fg.pid);
        field.marked = composing.then_some(true);
        if let (Some(pt), Some(c)) = (raw.font_pt, field.caret) {
            let dpi = dpi_at(c.rect.x, c.rect.y + c.rect.h / 2.0);
            field.font_size = Some(keymap::pt_to_px(pt, dpi));
        }
        field.read_ms = t0.elapsed().as_secs_f64() * 1000.0;
        Ok(field)
    }

    fn input_source(&mut self) -> InputSource {
        match process::foreground() {
            Some(fg) => ime::input_source(fg.focus, fg.tid),
            None => InputSource::default(),
        }
    }

    fn secure_input(&mut self) -> bool {
        // Windows 没有 macOS「安全输入」那样的全局状态；密码框按输入框自己的 IsPassword 判断
        false
    }

    fn shutdown(&mut self) {
        self.uia = Uia::new();
    }
}
