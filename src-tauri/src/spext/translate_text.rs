//! 文字翻译（M4）：选中一段文字 → 按快捷键 → 译文替换选区。流程和「对不上就不动」的规矩在
//! `spext_core::translate::selection`，这里只接快捷键、设置、LLM 请求、提示和悬浮窗；
//! 读写选区由平台实现：macOS 在 `translate_mac.rs`（辅助功能 + 模拟 ⌘C），Windows 在
//! `spext-assist-win` 的 `selection`（UI Automation + 模拟 Ctrl+C）。
//!
//! - 方向自动：原文是中文译成外语（默认英文），其他语言译成中文；两种语言都能在设置里改。
//! - 没有选中时默认什么都不做；打开「没有选中时翻译整个输入框」后，只在能可靠读到整个输入框时才翻译。
//! - 替换用粘贴（不加尾随空格、不自动发送），之后撤销用应用自己的 ⌘Z / Ctrl+Z。
//!   替换后作废「粘贴原文」的记录（它记的是上一次听写，光标位置已经不对了）。
//! - 长文按段落、句子切成每段不超过 600 字逐段翻译，最多 4000 字；任何一段失败整体失败，不做半截替换。

use crate::actions::ShortcutAction;
use crate::notices::{self, Notice, NoticeCode, NoticeSource};
use crate::settings::{get_settings, PasteMethod, ShortcutBinding};
use log::{debug, info, warn};
use spext_core::translate::selection::{self, Config, CopyReason, Outcome, Skip};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tauri::AppHandle;

/// 快捷键的 binding id。
pub const BINDING_ID: &str = "spext_translate_selection";

/// 默认快捷键。macOS：⌥⇧S（⌥S 打出 ß、⌥⇧S 打出 Í，很少用）；
/// Windows / Linux：Ctrl+Alt+Shift+S（Ctrl+Shift+S 是「另存为」，Ctrl+Alt+S 是 QQ 等软件的截图 / 设置）。
#[cfg(target_os = "macos")]
pub const DEFAULT_SHORTCUT: &str = "option+shift+s";
#[cfg(not(target_os = "macos"))]
pub const DEFAULT_SHORTCUT: &str = "ctrl+alt+shift+s";

/// `spext::undo::add_default_binding` 里调用：默认快捷键表加上这一个（升级的用户也有）。
pub fn add_default_binding(bindings: &mut HashMap<String, ShortcutBinding>) {
    bindings.insert(
        BINDING_ID.to_string(),
        ShortcutBinding {
            id: BINDING_ID.to_string(),
            name: "Translate Selection".to_string(),
            description: "Translates the selected text and replaces it with the translation."
                .to_string(),
            default_binding: DEFAULT_SHORTCUT.to_string(),
            current_binding: DEFAULT_SHORTCUT.to_string(),
        },
    );
}

/// 存进提示详情（日志、排查用）的代码。
pub fn copy_reason_code(r: CopyReason) -> &'static str {
    match r {
        CopyReason::SelectionChanged => "selection_changed",
        CopyReason::AppChanged => "app_changed",
        CopyReason::FieldChanged => "field_changed",
        CopyReason::ReadOnly => "read_only",
        CopyReason::CannotPaste => "cannot_paste",
        CopyReason::PasteFailed => "paste_failed",
        CopyReason::Unverified => "unverified",
    }
}

/// 什么都没做时要不要提示：没选中、密码框什么都不说（按快捷键本来就可能是误触）；
/// 太长、读不到要说，不然用户不知道为什么没反应。
fn skip_notice(skip: Skip) -> Option<&'static str> {
    match skip {
        Skip::Password | Skip::NothingSelected => None,
        Skip::TooLong { .. } => Some("too_long"),
        Skip::Unreadable => Some("unreadable"),
    }
}

/// 读写选区的平台实现。
fn host(app: &AppHandle) -> Option<Box<dyn selection::SelectionHost>> {
    #[cfg(target_os = "macos")]
    return Some(Box::new(super::translate_mac::MacSelection::new(
        app.clone(),
    )));
    #[cfg(target_os = "windows")]
    {
        let _ = app;
        return Some(Box::new(spext_assist_win::selection::WinSelection::new()));
    }
    #[allow(unreachable_code)]
    {
        let _ = app;
        None
    }
}

static BUSY: AtomicBool = AtomicBool::new(false);

fn raise(app: &AppHandle, code: NoticeCode, detail: &str) {
    notices::raise(
        app,
        Notice::new(code, NoticeSource::Dictation).with_detail(Some(detail.to_string())),
    );
}

fn translate_selection(app: &AppHandle) {
    // 修饰键还按着时读选区、按 ⌘C 都会串键
    super::undo::wait_for_modifiers();
    let settings = get_settings(app);
    // 启用了自建识别翻译服务就用它，不需要 LLM
    let gateway = super::gateway::active(app);
    if gateway.is_none() && !super::llm::provider_ready(&settings) {
        info!("Translate selection: no LLM provider is set up");
        raise(app, NoticeCode::TranslateFailed, "not_configured");
        return;
    }
    let Some(mut host) = host(app) else {
        debug!("Translate selection: not supported on this platform");
        return;
    };
    let ts = super::translate::load_settings(app);
    let cfg = Config {
        whole_field_when_empty: ts.whole_field_when_empty,
        // 「不粘贴」、外部脚本、自动发送（粘贴后会按回车把消息发出去）：不替换，放进剪贴板
        can_paste: !matches!(
            settings.paste_method,
            PasteMethod::None | PasteMethod::ExternalScript
        ) && !settings.auto_submit,
        ..Config::default()
    };
    let mut shown = false;
    let outcome = selection::run(
        host.as_mut(),
        &cfg,
        |source| ts.direction(source),
        |piece, target| {
            if !shown {
                shown = true;
                crate::utils::show_processing_overlay(app);
                super::translate::announce(
                    app,
                    &target
                        .code()
                        .map_or_else(|| target.name.clone(), str::to_string),
                    piece,
                );
            }
            let terms = super::lexicon::latin_terms(piece, &settings);
            tauri::async_runtime::block_on(async {
                match &gateway {
                    Some(gateway) => {
                        super::gateway::translate(gateway, piece, target, &terms).await
                    }
                    None => {
                        super::translate::translate_text(
                            &settings,
                            piece,
                            target,
                            &terms,
                            ts.base_timeout_ms,
                            super::correction::request,
                        )
                        .await
                    }
                }
            })
        },
    );
    match outcome {
        Outcome::Replaced {
            source,
            translation,
            how,
            verified,
            ..
        } => {
            info!(
                "Translate selection: replaced {} chars with {} chars ({how:?}, verified {verified:?})",
                source.chars().count(),
                translation.chars().count()
            );
            // 上一次听写的「粘贴原文」不再适用（它按退格删，光标已经不在那里了）；
            // 「修正上一句」替换前自己会核对光标前的文字，不用管
            super::undo::forget();
            if shown {
                super::overlay::finish(app, || true);
            }
        }
        Outcome::Copied { why, .. } => {
            info!(
                "Translate selection: copied instead ({})",
                copy_reason_code(why)
            );
            raise(app, NoticeCode::TranslateCopied, copy_reason_code(why));
        }
        Outcome::Failed { failure, .. } => {
            warn!("Translate selection failed: {}", failure.code());
            raise(app, NoticeCode::TranslateFailed, failure.code());
        }
        Outcome::Skipped(skip) => {
            info!("Translate selection: nothing done ({skip:?})");
            if let Some(code) = skip_notice(skip) {
                raise(app, NoticeCode::TranslateFailed, code);
            } else if shown {
                crate::utils::hide_recording_overlay(app);
            }
        }
    }
}

struct TranslateSelectionAction;

impl ShortcutAction for TranslateSelectionAction {
    fn start(&self, _app: &AppHandle, _binding_id: &str, _shortcut_str: &str) {}

    fn stop(&self, app: &AppHandle, _binding_id: &str, _shortcut_str: &str) {
        // 上一次还没完（等 LLM）时再按不重复翻译
        if BUSY.swap(true, Ordering::SeqCst) {
            debug!("Translate selection: already running");
            return;
        }
        let app = app.clone();
        let spawned = std::thread::Builder::new()
            .name("spext-translate-selection".into())
            .spawn(move || {
                translate_selection(&app);
                BUSY.store(false, Ordering::SeqCst);
            });
        if let Err(e) = spawned {
            BUSY.store(false, Ordering::SeqCst);
            warn!("Failed to start translate selection: {e}");
        }
    }
}

/// `spext::undo::register` 里调用：加上这个快捷键的动作。
pub fn register(map: &mut HashMap<String, Arc<dyn ShortcutAction>>) {
    map.insert(
        BINDING_ID.to_string(),
        Arc::new(TranslateSelectionAction) as Arc<dyn ShortcutAction>,
    );
}

/// 托盘标题（中文界面用中文），文字在 SPEXT 自己这里，不改上游翻译文件。
pub fn tray_title(code: NoticeCode, strings: &crate::tray_i18n::TrayStrings) -> &'static str {
    let chinese = ["zh", "zh-TW"].into_iter().any(|locale| {
        crate::tray_i18n::get_tray_translations(Some(locale.to_string())).transcription_failed_title
            == strings.transcription_failed_title
    });
    match (code, chinese) {
        (NoticeCode::TranslationFailed, true) => "翻译失败，已输入原文",
        (NoticeCode::TranslationFailed, false) => "Translation Failed, Typed the Original",
        (NoticeCode::TranslateCopied, true) => "译文已复制",
        (NoticeCode::TranslateCopied, false) => "Translation Copied",
        (_, true) => "翻译失败",
        (_, false) => "Translation Failed",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tray_titles_follow_the_tray_language() {
        let zh = crate::tray_i18n::get_tray_translations(Some("zh".into()));
        let en = crate::tray_i18n::get_tray_translations(Some("en".into()));
        assert_eq!(
            tray_title(NoticeCode::TranslationFailed, &zh),
            "翻译失败，已输入原文"
        );
        assert_eq!(
            tray_title(NoticeCode::TranslateCopied, &en),
            "Translation Copied"
        );
        assert_eq!(tray_title(NoticeCode::TranslateFailed, &zh), "翻译失败");
    }

    #[test]
    fn only_long_or_unreadable_selections_are_reported() {
        assert_eq!(skip_notice(Skip::NothingSelected), None);
        assert_eq!(skip_notice(Skip::Password), None);
        assert_eq!(skip_notice(Skip::TooLong { chars: 5000 }), Some("too_long"));
        assert_eq!(skip_notice(Skip::Unreadable), Some("unreadable"));
    }

    /// 每个原因在界面上都有中英文说明（src/spext/locales 的 spext.translate.copied.* / reason.*）。
    #[test]
    fn every_reason_is_translated() {
        for locale in [
            include_str!("../../../src/spext/locales/zh.json"),
            include_str!("../../../src/spext/locales/en.json"),
        ] {
            let json: serde_json::Value = serde_json::from_str(locale).unwrap();
            for r in [
                CopyReason::SelectionChanged,
                CopyReason::AppChanged,
                CopyReason::FieldChanged,
                CopyReason::ReadOnly,
                CopyReason::CannotPaste,
                CopyReason::PasteFailed,
                CopyReason::Unverified,
            ] {
                assert!(json["translate"]["copied"][copy_reason_code(r)].is_string());
            }
            for code in ["too_long", "unreadable"] {
                assert!(json["translate"]["reason"][code].is_string(), "{code}");
            }
        }
    }
}
