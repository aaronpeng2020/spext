//! UI Automation：专用的 MTA 线程读焦点输入框。
//!
//! 别的应用的 UIA 提供者可能很慢甚至卡死（跨进程调用）。所以所有 UIA 调用都在一个专用线程上做，调用方只等
//! 一个带超时的回答；线程卡住期间新的请求直接失败（不排队）；卡住太久就放弃这个线程、新开一个。

// windows 的控件类型常量是驼峰命名，match 里直接用
#![allow(non_upper_case_globals)]

use crate::keymap;
use spext_core::autocomplete::assist::{FieldKind, Rect};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::{Interface, BOOL};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
    SAFEARRAY,
};
use windows::Win32::System::Ole::{
    SafeArrayDestroy, SafeArrayGetElement, SafeArrayGetLBound, SafeArrayGetUBound,
};
use windows::Win32::UI::Accessibility::*;

/// 一次读的超时（调用方等这么久）。
pub const READ_TIMEOUT: Duration = Duration::from_millis(300);
/// 线程卡住超过这么久就放弃它、新开一个。
const ABANDON_AFTER_MS: u64 = 5_000;
/// 最多放弃几个线程（再多就一直报读不到，免得线程越积越多）。
const MAX_ABANDONED: usize = 4;

/// 读到的原始结果（坐标是物理像素）。
#[derive(Debug, Clone, Default)]
pub struct Raw {
    pub kind: FieldKind,
    pub role: String,
    pub field_id: u64,
    pub before: String,
    pub after: String,
    pub selection_len: usize,
    pub zero: Option<Rect>,
    pub prev: Option<Rect>,
    pub next: Option<Rect>,
    pub field: Option<Rect>,
    /// 只有 ValuePattern：光标位置是猜的（末尾）
    pub value_only: bool,
    pub font_pt: Option<f64>,
    /// TextEdit pattern 报的组字状态（`None`：不支持）
    pub composing: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fail {
    /// 拿不到焦点元素
    NoFocus,
    /// 读失败、超时、线程忙
    Failed,
}

/// 在 UIA 线程上跑的闭包（拿不到 UIA 时参数是 `None`）。
type CallJob = Box<dyn FnOnce(Option<&IUIAutomation>) + Send>;

enum Job {
    Read {
        max_before: usize,
        reply: Sender<Result<Raw, Fail>>,
    },
    /// 别的读写（文字翻译的选区，见 `selection`）：在 UIA 线程上跑一个闭包
    Call(CallJob),
}

struct Worker {
    tx: Sender<Job>,
    /// 正在做的请求从什么时候开始（毫秒，从 `epoch` 起；0 表示空闲）
    busy_since: Arc<AtomicU64>,
}

pub struct Uia {
    worker: Option<Worker>,
    abandoned: usize,
    epoch: Instant,
}

impl Default for Uia {
    fn default() -> Self {
        Self::new()
    }
}

impl Uia {
    pub fn new() -> Self {
        Self {
            worker: None,
            abandoned: 0,
            epoch: Instant::now(),
        }
    }

    fn now_ms(&self) -> u64 {
        self.epoch.elapsed().as_millis() as u64 + 1
    }

    fn spawn(&mut self) -> Option<&Worker> {
        if self.worker.is_none() {
            if self.abandoned >= MAX_ABANDONED {
                return None;
            }
            let (tx, rx) = channel::<Job>();
            let busy = Arc::new(AtomicU64::new(0));
            let busy2 = busy.clone();
            std::thread::Builder::new()
                .name("spext-uia".into())
                .spawn(move || thread_main(rx, busy2))
                .ok()?;
            self.worker = Some(Worker {
                tx,
                busy_since: busy,
            });
        }
        self.worker.as_ref()
    }

    /// 在 UIA 线程上跑 `f`，最多等 `timeout`。线程忙、超时、没有 UIA 时失败。
    pub fn call<R: Send + 'static>(
        &mut self,
        timeout: Duration,
        f: impl FnOnce(&IUIAutomation) -> Option<R> + Send + 'static,
    ) -> Result<R, Fail> {
        let now = self.now_ms();
        if !self.check_busy(now) {
            return Err(Fail::Failed);
        }
        let w = self.spawn().ok_or(Fail::Failed)?;
        let (rtx, rrx) = channel();
        w.busy_since.store(now, Ordering::SeqCst);
        let job = Job::Call(Box::new(move |uia| {
            let r = uia.and_then(|u| {
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(u)))
                    .ok()
                    .flatten()
            });
            let _ = rtx.send(r);
        }));
        if w.tx.send(job).is_err() {
            self.worker = None;
            return Err(Fail::Failed);
        }
        match rrx.recv_timeout(timeout) {
            Ok(Some(r)) => Ok(r),
            Ok(None) | Err(RecvTimeoutError::Timeout) => Err(Fail::Failed),
            Err(RecvTimeoutError::Disconnected) => {
                self.worker = None;
                Err(Fail::Failed)
            }
        }
    }

    /// 线程可用（空闲，或卡太久被放弃了）返回 true。
    fn check_busy(&mut self, now: u64) -> bool {
        if let Some(w) = &self.worker {
            let since = w.busy_since.load(Ordering::SeqCst);
            if since != 0 {
                if now.saturating_sub(since) > ABANDON_AFTER_MS {
                    log::warn!("spext-uia: a UI Automation call has been stuck for over 5 s; abandoning that thread");
                    self.worker = None;
                    self.abandoned += 1;
                } else {
                    return false;
                }
            }
        }
        true
    }

    /// 读焦点输入框。线程忙（上一个请求还卡着）时立刻失败。
    pub fn read(&mut self, max_before: usize) -> Result<Raw, Fail> {
        let now = self.now_ms();
        if let Some(w) = &self.worker {
            let since = w.busy_since.load(Ordering::SeqCst);
            if since != 0 {
                if now.saturating_sub(since) > ABANDON_AFTER_MS {
                    log::warn!("spext-uia: a UI Automation call has been stuck for over 5 s; abandoning that thread");
                    self.worker = None;
                    self.abandoned += 1;
                } else {
                    return Err(Fail::Failed);
                }
            }
        }
        let w = self.spawn().ok_or(Fail::Failed)?;
        let (rtx, rrx) = channel();
        w.busy_since.store(now, Ordering::SeqCst);
        if w.tx
            .send(Job::Read {
                max_before,
                reply: rtx,
            })
            .is_err()
        {
            self.worker = None;
            return Err(Fail::Failed);
        }
        match rrx.recv_timeout(READ_TIMEOUT) {
            Ok(r) => r,
            Err(RecvTimeoutError::Timeout) => Err(Fail::Failed),
            Err(RecvTimeoutError::Disconnected) => {
                self.worker = None;
                Err(Fail::Failed)
            }
        }
    }
}

fn thread_main(rx: Receiver<Job>, busy: Arc<AtomicU64>) {
    crate::per_monitor_dpi_thread();
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let uia = create();
    while let Ok(job) = rx.recv() {
        match job {
            Job::Read { max_before, reply } => {
                let r = match &uia {
                    Some(u) => std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        read_focused(u, max_before)
                    }))
                    .unwrap_or(Err(Fail::Failed)),
                    None => Err(Fail::Failed),
                };
                busy.store(0, Ordering::SeqCst);
                let _ = reply.send(r);
            }
            Job::Call(f) => {
                f(uia.as_ref());
                busy.store(0, Ordering::SeqCst);
            }
        }
    }
    drop(uia);
    unsafe { CoUninitialize() };
}

/// 建 UIA 客户端，设上跨进程调用的超时。
pub fn create() -> Option<IUIAutomation> {
    unsafe {
        let uia: IUIAutomation = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)
            .or_else(|_| CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER))
            .ok()?;
        if let Ok(u2) = uia.cast::<IUIAutomation2>() {
            let _ = u2.SetConnectionTimeout(1000);
            let _ = u2.SetTransactionTimeout(500);
        }
        Some(uia)
    }
}

/// `SAFEARRAY` 的 double 数组 → 矩形（并释放数组）。
fn rects(sa: *mut SAFEARRAY) -> Vec<Rect> {
    if sa.is_null() {
        return Vec::new();
    }
    let mut vals = Vec::new();
    unsafe {
        let lo = SafeArrayGetLBound(sa, 1).unwrap_or(0);
        let hi = SafeArrayGetUBound(sa, 1).unwrap_or(-1);
        for i in lo..=hi {
            let mut v = 0f64;
            if SafeArrayGetElement(sa, &i, (&mut v as *mut f64).cast()).is_ok() {
                vals.push(v);
            }
        }
        let _ = SafeArrayDestroy(sa);
    }
    keymap::rects_from(&vals)
        .into_iter()
        .map(|[x, y, w, h]| Rect::new(x, y, w, h))
        .collect()
}

pub(crate) fn runtime_id_hash(el: &IUIAutomationElement) -> u64 {
    let mut h = DefaultHasher::new();
    unsafe {
        if let Ok(sa) = el.GetRuntimeId() {
            if !sa.is_null() {
                let lo = SafeArrayGetLBound(sa, 1).unwrap_or(0);
                let hi = SafeArrayGetUBound(sa, 1).unwrap_or(-1);
                for i in lo..=hi {
                    let mut v = 0i32;
                    if SafeArrayGetElement(sa, &i, (&mut v as *mut i32).cast()).is_ok() {
                        v.hash(&mut h);
                    }
                }
                let _ = SafeArrayDestroy(sa);
            }
        }
    }
    h.finish()
}

fn control_name(ct: UIA_CONTROLTYPE_ID) -> &'static str {
    match ct {
        UIA_EditControlTypeId => "Edit",
        UIA_DocumentControlTypeId => "Document",
        UIA_ComboBoxControlTypeId => "ComboBox",
        UIA_GroupControlTypeId => "Group",
        UIA_PaneControlTypeId => "Pane",
        UIA_CustomControlTypeId => "Custom",
        UIA_TextControlTypeId => "Text",
        UIA_WindowControlTypeId => "Window",
        UIA_ButtonControlTypeId => "Button",
        UIA_ListItemControlTypeId => "ListItem",
        UIA_DataItemControlTypeId => "DataItem",
        _ => "Other",
    }
}

pub(crate) fn text(r: &IUIAutomationTextRange) -> String {
    unsafe { r.GetText(-1).map(|s| s.to_string()).unwrap_or_default() }
}

/// 读焦点输入框（在 UIA 线程上调）。
pub fn read_focused(uia: &IUIAutomation, max_before: usize) -> Result<Raw, Fail> {
    unsafe {
        let el = uia.GetFocusedElement().map_err(|_| Fail::NoFocus)?;
        let ct = el.CurrentControlType().unwrap_or_default();
        let class = el
            .CurrentClassName()
            .map(|s| s.to_string())
            .unwrap_or_default();
        let framework = el
            .CurrentFrameworkId()
            .map(|s| s.to_string())
            .unwrap_or_default();
        let mut raw = Raw {
            role: format!("{}/{}/{}", control_name(ct), class, framework),
            field_id: runtime_id_hash(&el),
            ..Raw::default()
        };
        raw.field = el.CurrentBoundingRectangle().ok().and_then(|r| {
            let w = f64::from(r.right - r.left);
            let h = f64::from(r.bottom - r.top);
            (w > 0.0 && h > 0.0).then(|| Rect::new(f64::from(r.left), f64::from(r.top), w, h))
        });
        if el.CurrentIsPassword().map(|b| b.as_bool()).unwrap_or(false) {
            raw.kind = FieldKind::Password;
            return Ok(raw);
        }
        let tp2: Option<IUIAutomationTextPattern2> =
            el.GetCurrentPatternAs(UIA_TextPattern2Id).ok();
        let tp: Option<IUIAutomationTextPattern> = match &tp2 {
            Some(p) => p.cast().ok(),
            None => el.GetCurrentPatternAs(UIA_TextPatternId).ok(),
        };
        let vp: Option<IUIAutomationValuePattern> = el.GetCurrentPatternAs(UIA_ValuePatternId).ok();
        let read_only = vp
            .as_ref()
            .and_then(|v| v.CurrentIsReadOnly().ok())
            .map(|b| b.as_bool());

        // 光标：TextPattern2 的 GetCaretRange；没有就用选区的第一个区间
        let mut caret_active = false;
        let mut caret: Option<IUIAutomationTextRange> = None;
        if let Some(p) = &tp2 {
            let mut active = BOOL(0);
            if let Ok(r) = p.GetCaretRange(&mut active) {
                caret_active = active.as_bool();
                caret = Some(r);
            }
        }
        let selection: Option<IUIAutomationTextRange> = tp
            .as_ref()
            .and_then(|p| p.GetSelection().ok())
            .and_then(|arr| {
                (arr.Length().unwrap_or(0) > 0)
                    .then(|| arr.GetElement(0).ok())
                    .flatten()
            });

        // TextEdit pattern 只给可编辑的文字控件（微软文档；Chromium 给 contenteditable 也实现了它，
        // 但 contenteditable 没有 ValuePattern、没有 TextPattern2，CI 的兼容表里因此读成「不是输入框」）
        let te: Option<IUIAutomationTextEditPattern> =
            el.GetCurrentPatternAs(UIA_TextEditPatternId).ok();
        let editable = match ct {
            UIA_EditControlTypeId => read_only != Some(true),
            UIA_DocumentControlTypeId => {
                read_only == Some(false) || caret_active || (te.is_some() && selection.is_some())
            }
            // 网页的 contenteditable、Electron 等：值可改，或者 TextPattern2 说光标是活动的，
            // 或者有 TextEdit pattern 并且有光标（选区）
            _ => {
                read_only == Some(false)
                    || (tp.is_some() && caret_active)
                    || (tp.is_some() && te.is_some() && selection.is_some())
            }
        };
        if !editable {
            raw.kind = FieldKind::Other;
            return Ok(raw);
        }
        raw.kind = FieldKind::Text;
        if let Some(te) = &te {
            raw.composing = Some(match te.GetActiveComposition() {
                Ok(r) => !text(&r).is_empty(),
                Err(_) => false,
            });
        }

        if let Some(sel) = &selection {
            let same = sel
                .CompareEndpoints(
                    TextPatternRangeEndpoint_Start,
                    sel,
                    TextPatternRangeEndpoint_End,
                )
                .unwrap_or(0);
            if same != 0 {
                raw.selection_len = sel
                    .GetText(1000)
                    .map(|s| s.to_string().chars().count().max(1))
                    .unwrap_or(1);
            }
        }
        let caret = match caret.or(selection) {
            Some(c) => c,
            None => {
                // 只有 ValuePattern：整个值，光标当作在末尾
                let Some(v) = vp else {
                    return Err(Fail::Failed);
                };
                let value = v.CurrentValue().map(|s| s.to_string()).unwrap_or_default();
                let chars: Vec<char> = value.chars().collect();
                let start = chars.len().saturating_sub(max_before);
                raw.before = chars[start..].iter().collect();
                raw.value_only = true;
                return Ok(raw);
            }
        };

        // 光标前：起点往前挪 max_before 个字，终点放到光标
        if let Ok(b) = caret.Clone() {
            let _ = b.MoveEndpointByRange(
                TextPatternRangeEndpoint_End,
                &caret,
                TextPatternRangeEndpoint_Start,
            );
            let _ = b.MoveEndpointByUnit(
                TextPatternRangeEndpoint_Start,
                TextUnit_Character,
                -(max_before.min(100_000) as i32),
            );
            raw.before = text(&b);
        }
        // 光标后：到这一行结束（最多 200 个字）
        if let Ok(a) = caret.Clone() {
            let _ = a.MoveEndpointByRange(
                TextPatternRangeEndpoint_Start,
                &caret,
                TextPatternRangeEndpoint_End,
            );
            let _ = a.MoveEndpointByUnit(TextPatternRangeEndpoint_End, TextUnit_Character, 200);
            raw.after = keymap::line_rest(&text(&a));
        }

        // 光标矩形：空区间（常常是空的）→ 前一个字 → 后一个字
        raw.zero = caret
            .GetBoundingRectangles()
            .map(rects)
            .ok()
            .and_then(|v| v.last().copied());
        let at_line_start = raw.before.is_empty() || raw.before.ends_with(['\n', '\r']);
        let mut font_range = None;
        if !at_line_start {
            if let Ok(p) = caret.Clone() {
                let _ = p.MoveEndpointByRange(
                    TextPatternRangeEndpoint_End,
                    &caret,
                    TextPatternRangeEndpoint_Start,
                );
                let _ =
                    p.MoveEndpointByUnit(TextPatternRangeEndpoint_Start, TextUnit_Character, -1);
                raw.prev = p
                    .GetBoundingRectangles()
                    .map(rects)
                    .ok()
                    .and_then(|v| v.last().copied());
                font_range = Some(p);
            }
        }
        if raw.prev.is_none() && !raw.after.is_empty() {
            if let Ok(n) = caret.Clone() {
                let _ = n.MoveEndpointByRange(
                    TextPatternRangeEndpoint_Start,
                    &caret,
                    TextPatternRangeEndpoint_Start,
                );
                let _ = n.MoveEndpointByRange(
                    TextPatternRangeEndpoint_End,
                    &caret,
                    TextPatternRangeEndpoint_Start,
                );
                let _ = n.MoveEndpointByUnit(TextPatternRangeEndpoint_End, TextUnit_Character, 1);
                raw.next = n
                    .GetBoundingRectangles()
                    .map(rects)
                    .ok()
                    .and_then(|v| v.first().copied());
                if font_range.is_none() {
                    font_range = Some(n);
                }
            }
        }
        if let Some(r) = font_range {
            if let Ok(v) = r.GetAttributeValue(UIA_FontSizeAttributeId) {
                raw.font_pt = f64::try_from(&v).ok().filter(|s| *s > 0.0);
            }
        }
        Ok(raw)
    }
}
