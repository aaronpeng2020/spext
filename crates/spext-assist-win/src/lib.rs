//! SPEXT 联想补全的 Windows 实现（M3 工作包 3，设计见 docs/m3.md「工作包 3」）。
//!
//! 平台无关的状态机、按键决定、应用策略、写入校验都在 `spext_core::autocomplete::assist`；这里只实现它的
//! 四个 trait：
//!
//! - [`WinReader`]（`ContextReader`）：前台窗口的进程和 exe 名；UI Automation 读焦点输入框（专用 MTA 线程、带超时）；
//!   管理员窗口认出来、不读；输入法状态（键盘布局 + IMM 的转换模式）；
//! - [`WinGhost`]（`GhostView`）：自己线程上不抢焦点、鼠标穿透、置顶的分层窗口；
//! - [`WinHook`]（`KeyInterceptor`）：自己线程上的低级键盘 / 鼠标钩子，回调只读原子量；钩子被系统静默摘掉时
//!   在 `maintain` 里发现并重装；
//! - [`WinWriter`]（`TextWriter`）：`SendInput` 的 Unicode 按键，或者借剪贴板粘贴。
//!
//! 不依赖 Tauri（测试程序和探测程序不链接窗口运行时）。别的平台上只有 [`keymap`] 这些纯函数。

pub mod keymap;

#[cfg(windows)]
mod ghost;
#[cfg(windows)]
mod hook;
#[cfg(windows)]
mod ime;
#[cfg(windows)]
mod process;
#[cfg(windows)]
mod reader;
#[cfg(windows)]
pub mod selection;
#[cfg(windows)]
mod uia;
#[cfg(windows)]
mod writer;

#[cfg(windows)]
pub mod testkit;

#[cfg(windows)]
pub use ghost::WinGhost;
#[cfg(windows)]
pub use hook::{HookStats, WinHook};
#[cfg(windows)]
pub use reader::WinReader;
#[cfg(windows)]
pub use writer::WinWriter;

/// 让本线程按「每显示器 DPI 感知 v2」处理坐标（UIA 给的和窗口用的都是物理像素）。
/// 应用里 Tauri 已经给整个进程设了；测试程序和我们自己的线程再设一次，不依赖调用方。
#[cfg(windows)]
pub fn per_monitor_dpi_thread() {
    use windows::Win32::UI::HiDpi::{
        SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
    };
    unsafe {
        let _ = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}

/// 整个进程按「每显示器 DPI 感知 v2」（测试和探测程序用；应用里 Tauri 已经设过，再设会失败，无害）。
#[cfg(windows)]
pub fn per_monitor_dpi_process() {
    use windows::Win32::UI::HiDpi::{
        SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
    };
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}

/// 一套 Windows 实现（`runner::start` 要的 [`Platform`](spext_core::autocomplete::assist::runner::Platform)）。
#[cfg(windows)]
pub fn platform() -> spext_core::autocomplete::assist::runner::Platform {
    spext_core::autocomplete::assist::runner::Platform {
        reader: Box::new(WinReader::new()),
        ghost: Box::new(WinGhost::new()),
        interceptor: Box::new(WinHook::new()),
        writer: Box::new(WinWriter::new()),
    }
}
