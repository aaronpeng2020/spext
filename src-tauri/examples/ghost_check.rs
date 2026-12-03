//! 灰字窗口的自检（M3 工作包 2）：建一个灰字窗口、显示、量一下、收起，打印结果后退出。
//!
//! 不需要任何权限，不建事件拦截，不碰键盘和剪贴板，也不启动应用。
//!
//! ```bash
//! cd src-tauri && cargo run --example ghost_check
//! ```

#[cfg(target_os = "macos")]
fn main() {
    use handy_app_lib::spext::assist_mac::ghost_selftest;
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};
    use spext_core::autocomplete::assist::{Caret, CaretSource, Ghost, Rect};

    let mtm = MainThreadMarker::new().expect("must run on the main thread");
    let app = NSApplication::sharedApplication(mtm);
    // 不出现在程序坞里，不抢前台
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);

    let mut ok = true;
    for (source, label) in [
        (CaretSource::Exact, "exact"),
        (CaretSource::Estimated, "estimated"),
    ] {
        let g = Ghost {
            text: "联想补全自检 self-check".into(),
            caret: Caret {
                rect: Rect::new(240.0, 240.0, 0.0, 18.0),
                source,
            },
            font_size: 14.0,
        };
        let r = ghost_selftest(&g).expect("ghost_selftest needs the main thread");
        println!("[{label}] {r:?}");
        let pass = r.visible
            && !r.key_window
            && r.ignores_mouse
            && r.level == 25
            && !r.visible_after_hide
            && r.frame.2 > 10.0
            && r.frame.3 > 10.0;
        println!("[{label}] {}", if pass { "PASS" } else { "FAIL" });
        ok &= pass;
    }
    std::process::exit(if ok { 0 } else { 1 });
}

#[cfg(not(target_os = "macos"))]
fn main() {
    println!("macOS only");
}
