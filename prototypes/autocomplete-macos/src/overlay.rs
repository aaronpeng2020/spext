//! 灰字悬浮窗：透明、不抢焦点、鼠标穿透的 NSPanel，贴在光标右边显示联想文字。
//! 只能在主线程上创建和操作（objc2 用 MainThreadMarker 在编译期保证）。

use crate::logic::{ax_to_appkit_origin, font_size_for_caret, Rect};
use objc2::rc::Retained;
use objc2::MainThreadMarker;
use objc2_app_kit::{
    NSBackingStoreType, NSBitmapImageFileType, NSColor, NSFont, NSPanel, NSTextField, NSWindowCollectionBehavior,
    NSWindowStyleMask,
};
use objc2_foundation::{NSDictionary, NSPoint, NSRect, NSSize, NSString};

/// kCGStatusWindowLevel：高于普通窗口和浮动面板，低于菜单和系统提示。
const STATUS_WINDOW_LEVEL: isize = 25;

pub struct Overlay {
    panel: Retained<NSPanel>,
    label: Retained<NSTextField>,
    mtm: MainThreadMarker,
}

impl Overlay {
    pub fn new(mtm: MainThreadMarker) -> Overlay {
        let rect = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(10.0, 10.0));
        let panel = unsafe {
            NSPanel::initWithContentRect_styleMask_backing_defer(
                mtm.alloc::<NSPanel>(),
                rect,
                // 无边框 + 不激活：显示和点击都不会让我们的进程变成前台应用，输入框保持焦点
                NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        unsafe {
            panel.setOpaque(false);
            panel.setBackgroundColor(Some(&NSColor::clearColor()));
            panel.setHasShadow(false);
            panel.setIgnoresMouseEvents(true); // 鼠标穿透
            // 注意顺序：setFloatingPanel(true) 会把 level 改回 NSFloatingWindowLevel(3)，所以先设它再设 level
            panel.setFloatingPanel(true);
            panel.setLevel(STATUS_WINDOW_LEVEL);
            panel.setHidesOnDeactivate(false); // 我们的进程永远不是前台，不能随失活隐藏
            panel.setBecomesKeyOnlyIfNeeded(true);
            panel.setReleasedWhenClosed(false);
            panel.setCollectionBehavior(
                NSWindowCollectionBehavior::CanJoinAllSpaces
                    | NSWindowCollectionBehavior::FullScreenAuxiliary
                    | NSWindowCollectionBehavior::Stationary
                    | NSWindowCollectionBehavior::IgnoresCycle,
            );
        }
        let label = NSTextField::labelWithString(&NSString::from_str(""), mtm);
        unsafe {
            label.setTextColor(Some(&NSColor::colorWithWhite_alpha(0.5, 0.85)));
            label.setDrawsBackground(false);
            label.setBezeled(false);
            label.setEditable(false);
            label.setSelectable(false);
        }
        panel.setContentView(Some(&label));
        Overlay { panel, label, mtm }
    }

    /// 在光标（Ax 坐标）右边显示灰字。
    pub fn show(&self, caret: &Rect, text: &str, primary_h: f64) {
        let size = font_size_for_caret(caret.h);
        unsafe {
            self.label.setFont(Some(&NSFont::systemFontOfSize(size)));
        }
        self.label.setStringValue(&NSString::from_str(text));
        self.label.sizeToFit();
        let fit = self.label.frame().size;
        let (x, y) = ax_to_appkit_origin(caret, primary_h, fit.height);
        // 留 1 像素间隙，不压住光标
        let frame = NSRect::new(NSPoint::new(x + 1.0, y), NSSize::new(fit.width + 2.0, fit.height));
        self.panel.setFrame_display(frame, true);
        // orderFrontRegardless：不激活我们的应用也能显示在最前；不调用 makeKeyWindow，焦点留在原输入框
        self.panel.orderFrontRegardless();
    }

    pub fn hide(&self) {
        self.panel.orderOut(None);
    }

    pub fn is_visible(&self) -> bool {
        self.panel.isVisible()
    }

    pub fn is_key(&self) -> bool {
        self.panel.isKeyWindow()
    }

    pub fn ignores_mouse(&self) -> bool {
        self.panel.ignoresMouseEvents()
    }

    #[allow(dead_code)]
    pub fn window_number(&self) -> isize {
        self.panel.windowNumber()
    }

    pub fn frame(&self) -> NSRect {
        self.panel.frame()
    }

    /// 把灰字视图画到 PNG（不需要屏幕录制权限，用来确认画出来的样子）。
    pub fn snapshot_png(&self, path: &str) -> Result<(), String> {
        let _ = self.mtm;
        let bounds = self.label.bounds();
        let rep = self.label.bitmapImageRepForCachingDisplayInRect(bounds).ok_or("bitmapImageRep 失败")?;
        self.label.cacheDisplayInRect_toBitmapImageRep(bounds, &rep);
        let data = unsafe { rep.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new()) }
            .ok_or("PNG 编码失败")?;
        std::fs::write(path, data.to_vec()).map_err(|e| e.to_string())
    }
}
