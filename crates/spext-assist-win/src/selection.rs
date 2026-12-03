//! 文字翻译（M4）的 Windows 实现：`spext_core::translate::selection::SelectionHost`。
//!
//! - 读选区：UI Automation 的 TextPattern（`GetSelection`），在联想补全同一个专用 MTA 线程上、带超时；
//!   选区起点 = 文档开头到选区起点那一段的长度（UTF-16）。密码框只报 `password`。
//!   能不能编辑看 ValuePattern 的 `IsReadOnly`（浏览器的网页正文是只读的）。
//! - 读不到选区（没有 TextPattern）时由流程退到模拟 Ctrl+C：先存下剪贴板，看序号变没变，读完还原。
//! - 整框模式：值 = TextPattern 的整个文档；控件报的长度 = ValuePattern 的值（两边对得上才算可靠）；
//!   全选 = `DocumentRange().Select()`。
//! - 替换：Ctrl+V（借剪贴板，之后还原），和联想补全的写入一样（`WinWriter::paste`）。

#![allow(non_upper_case_globals)]

use crate::uia::{self, Uia};
use crate::writer::{self, WinWriter};
use spext_core::translate::selection::{Copied, Sel, SelectionHost, Snapshot};
use std::time::Duration;
use windows::Win32::UI::Accessibility::*;

/// 一次 UIA 读写最多等多久（整框模式要读整个文档，比联想补全的 300 ms 宽一点）。
const TIMEOUT: Duration = Duration::from_millis(800);
/// 按 Ctrl+C 后最多等多久剪贴板变化。
const COPY_WAIT: Duration = Duration::from_millis(400);

pub struct WinSelection {
    uia: Uia,
    writer: WinWriter,
}

impl Default for WinSelection {
    fn default() -> Self {
        Self::new()
    }
}

impl WinSelection {
    pub fn new() -> Self {
        Self {
            uia: Uia::new(),
            writer: WinWriter::new(),
        }
    }
}

/// 读焦点控件的选区（在 UIA 线程上调）。
pub(crate) fn read_selection(u: &IUIAutomation, with_value: bool) -> Option<Snapshot> {
    unsafe {
        let el = u.GetFocusedElement().ok()?;
        let mut snap = Snapshot {
            field: Some(uia::runtime_id_hash(&el)),
            ..Snapshot::unknown()
        };
        if el.CurrentIsPassword().map(|b| b.as_bool()).unwrap_or(false) {
            snap.password = true;
            return Some(snap);
        }
        let ct = el.CurrentControlType().unwrap_or_default();
        let tp: Option<IUIAutomationTextPattern> = el
            .GetCurrentPatternAs::<IUIAutomationTextPattern2>(UIA_TextPattern2Id)
            .ok()
            .and_then(|p| windows::core::Interface::cast(&p).ok())
            .or_else(|| el.GetCurrentPatternAs(UIA_TextPatternId).ok());
        let vp: Option<IUIAutomationValuePattern> = el.GetCurrentPatternAs(UIA_ValuePatternId).ok();
        let read_only = vp
            .as_ref()
            .and_then(|v| v.CurrentIsReadOnly().ok())
            .map(|b| b.as_bool());
        snap.editable = match read_only {
            Some(ro) => Some(!ro),
            None if ct == UIA_EditControlTypeId => Some(true),
            None => None,
        };
        let Some(tp) = tp else {
            return Some(snap);
        };
        let sel = tp.GetSelection().ok().and_then(|arr| {
            (arr.Length().unwrap_or(0) > 0)
                .then(|| arr.GetElement(0).ok())
                .flatten()
        });
        let doc = tp.DocumentRange().ok();
        // 文档开头到 `at` 的起点有多少 UTF-16 单位
        let offset = |at: &IUIAutomationTextRange| -> Option<usize> {
            let pre = doc.as_ref()?.Clone().ok()?;
            pre.MoveEndpointByRange(
                TextPatternRangeEndpoint_End,
                at,
                TextPatternRangeEndpoint_Start,
            )
            .ok()?;
            Some(uia::text(&pre).encode_utf16().count())
        };
        snap.selection = match &sel {
            Some(r) => {
                let empty = r
                    .CompareEndpoints(
                        TextPatternRangeEndpoint_Start,
                        r,
                        TextPatternRangeEndpoint_End,
                    )
                    .unwrap_or(0)
                    == 0;
                if empty {
                    Sel::Caret { at: offset(r) }
                } else {
                    Sel::Text {
                        text: uia::text(r),
                        start: offset(r),
                    }
                }
            }
            None => Sel::Unknown,
        };
        if with_value {
            snap.value = doc.as_ref().map(uia::text);
            snap.reported_len = vp
                .as_ref()
                .and_then(|v| v.CurrentValue().ok())
                .map(|s| s.to_string().encode_utf16().count());
        }
        Some(snap)
    }
}

/// 把焦点控件的选区设成整个文档（在 UIA 线程上调）。
pub(crate) fn select_all(u: &IUIAutomation) -> Option<()> {
    unsafe {
        let el = u.GetFocusedElement().ok()?;
        let tp: IUIAutomationTextPattern = el.GetCurrentPatternAs(UIA_TextPatternId).ok()?;
        tp.DocumentRange().ok()?.Select().ok()
    }
}

impl SelectionHost for WinSelection {
    fn read(&mut self, with_value: bool) -> Option<Snapshot> {
        let app = crate::process::foreground().map(|f| f.pid.to_string());
        let mut snap = self
            .uia
            .call(TIMEOUT, move |u| read_selection(u, with_value))
            .ok()?;
        snap.app = app;
        Some(snap)
    }

    fn copy_selection(&mut self) -> Copied {
        match writer::copy_selection(COPY_WAIT) {
            Ok(Some(t)) => Copied::Text(t),
            Ok(None) => Copied::Nothing,
            Err(e) => Copied::Failed(e),
        }
    }

    fn select_all(&mut self) -> Result<(), String> {
        self.uia
            .call(TIMEOUT, select_all)
            .map_err(|e| format!("select all failed: {e:?}"))?;
        std::thread::sleep(Duration::from_millis(30));
        Ok(())
    }

    fn replace(&mut self, text: &str) -> Result<(), String> {
        self.writer.paste(text)?;
        // 给应用一点时间把文字写进控件，之后再读回来核对
        std::thread::sleep(Duration::from_millis(120));
        Ok(())
    }

    fn to_clipboard(&mut self, text: &str) -> Result<(), String> {
        writer::put_text(text)
    }
}
