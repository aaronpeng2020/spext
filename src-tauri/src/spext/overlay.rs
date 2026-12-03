//! SPEXT 的「波纹」悬浮窗样式（前端在 `src/spext/wave/`）。
//!
//! 样式本身是 Handy 的 `OverlayStyle` 多出来的一项 `Wave`：录音、识别、处理、提示的
//! 窗口行为和 `Minimal` 完全一样（同一个 266×50 的窗口、同样的位置和层级），只是前端画法不同。
//! 这里只多做两件事：
//! - 全新安装默认用波纹（Linux 上游默认不显示悬浮窗，保持不变）；
//! - 粘贴成功后先让悬浮窗显示「已输入」，停 [`DONE_HOLD`] 再隐藏（其他样式照旧立刻隐藏）。

use std::time::Duration;

use tauri::{AppHandle, Emitter};

use crate::settings::{get_settings, AppSettings, OverlayStyle};

/// 「已输入」在悬浮窗上停留多久。前端在最后 200 ms 自己淡出（`wave.css` 的 `spw-out`）。
pub const DONE_HOLD: Duration = Duration::from_millis(720);

/// 前端收到后显示「已输入」。
pub const DONE_EVENT: &str = "spext-overlay-done";

/// 全新安装的默认样式：上游默认显示悬浮窗的平台改成波纹，默认不显示的（Linux）不动。
pub fn apply_new_install_default(settings: &mut AppSettings) {
    if settings.overlay_style != OverlayStyle::None {
        settings.overlay_style = OverlayStyle::Wave;
    }
}

/// 只有波纹样式、而且这次会话的悬浮窗还在显示时，才先显示「已输入」。
fn shows_done(style: OverlayStyle, session_showing: bool) -> bool {
    style == OverlayStyle::Wave && session_showing
}

/// 粘贴成功、没有提示要显示时调用（代替上游的 `hide_recording_overlay`）。
///
/// `still_current` 判断这次会话是否还占着悬浮窗：停留期间如果又开始了新的录音，
/// 就不去隐藏新会话的悬浮窗。期间有提示接管了悬浮窗（`is_session_showing` 变成 false）也一样。
pub fn finish(app: &AppHandle, still_current: impl Fn() -> bool + Send + 'static) {
    let style = get_settings(app).overlay_style;
    if !shows_done(style, crate::overlay::is_session_showing()) {
        crate::utils::hide_recording_overlay(app);
        return;
    }
    let _ = app.emit_to("recording_overlay", DONE_EVENT, ());
    let app = app.clone();
    let spawned = std::thread::Builder::new()
        .name("spext-overlay-done".into())
        .spawn({
            let app = app.clone();
            move || {
                std::thread::sleep(DONE_HOLD);
                if still_current() && crate::overlay::is_session_showing() {
                    crate::utils::hide_recording_overlay(&app);
                }
            }
        });
    if let Err(e) = spawned {
        log::warn!("Failed to start the overlay done timer: {e}");
        crate::utils::hide_recording_overlay(&app);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::get_default_settings;

    #[test]
    fn new_install_uses_the_wave_unless_the_overlay_is_off() {
        let mut settings = get_default_settings();
        settings.overlay_style = OverlayStyle::Live;
        apply_new_install_default(&mut settings);
        assert_eq!(settings.overlay_style, OverlayStyle::Wave);

        settings.overlay_style = OverlayStyle::None;
        apply_new_install_default(&mut settings);
        assert_eq!(settings.overlay_style, OverlayStyle::None);
    }

    #[test]
    fn new_install_defaults_pick_the_wave_where_the_overlay_shows() {
        let mut settings = get_default_settings();
        crate::spext::apply_new_install_defaults(&mut settings);
        #[cfg(target_os = "linux")]
        assert_eq!(settings.overlay_style, OverlayStyle::None);
        #[cfg(not(target_os = "linux"))]
        assert_eq!(settings.overlay_style, OverlayStyle::Wave);
    }

    #[test]
    fn wave_is_stored_as_lowercase_and_reads_back() {
        let json = serde_json::to_string(&OverlayStyle::Wave).unwrap();
        assert_eq!(json, "\"wave\"");
        let back: OverlayStyle = serde_json::from_str(&json).unwrap();
        assert_eq!(back, OverlayStyle::Wave);
    }

    #[test]
    fn only_the_wave_style_holds_a_done_state() {
        assert!(shows_done(OverlayStyle::Wave, true));
        assert!(!shows_done(OverlayStyle::Wave, false));
        for style in [
            OverlayStyle::Minimal,
            OverlayStyle::Live,
            OverlayStyle::None,
        ] {
            assert!(!shows_done(style, true));
        }
    }
}
