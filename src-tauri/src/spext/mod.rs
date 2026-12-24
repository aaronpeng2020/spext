//! SPEXT 自己的品牌常量和开关。
//!
//! 规矩：SPEXT 的逻辑写在新文件里，上游 Handy 的文件只加调用点（见 docs/upstream.md）。

/// 用户看得见的产品名。
pub const APP_NAME: &str = "SPEXT";

/// 命令行 `--help` 里的简介。
pub const CLI_ABOUT: &str = "SPEXT - Speech to Text";

/// 发给 LLM 服务商的来源标识（OpenRouter 等会显示在用户的用量面板里）。
pub const REPO_URL: &str = "https://github.com/aaronpeng2020/spext";
pub const HTTP_USER_AGENT: &str = concat!(
    "SPEXT/",
    env!("CARGO_PKG_VERSION"),
    " (+https://github.com/aaronpeng2020/spext)"
);

/// 自动更新是不是关着：`tauri.conf.json` 里配了 SPEXT 自己的更新公钥和地址才打开，见 [`updater`]。
///
/// 关着时走上游给 Nix 包用的同一条「强制关闭」路径：前端不发起检查、托盘里去掉「检查更新」、
/// 设置里的开关锁定。
pub fn updater_disabled() -> bool {
    updater::disabled()
}

pub mod asr;
pub mod assist;
#[cfg(target_os = "macos")]
pub mod assist_mac;
pub mod autocomplete;
#[cfg(target_os = "macos")]
pub mod ax;
pub mod correction;
pub mod defaults;
pub mod entries;
pub mod fix;
pub mod gateway;
pub mod history;
pub mod hotkeys;
pub mod learning;
pub mod lexicon;
pub mod llm;
pub mod local_llm;
pub mod mirror;
pub mod modes;
pub mod overlay;
pub mod retention;
pub mod secrets;
pub mod sync;
pub mod translate;
#[cfg(target_os = "macos")]
pub mod translate_mac;
pub mod translate_text;
pub mod undo;
pub mod updater;

pub use defaults::apply_new_install_defaults;

/// Handy 的设置文件（SPEXT 自己的设置用其中的独立键，不改 Handy 的 `AppSettings`）。
pub(crate) fn settings_store(
    app: &tauri::AppHandle,
) -> Result<std::sync::Arc<tauri_plugin_store::Store<tauri::Wry>>, String> {
    use tauri_plugin_store::StoreExt;
    app.store(crate::portable::store_path(
        crate::settings::SETTINGS_STORE_PATH,
    ))
    .map_err(|e| format!("Failed to open settings store: {e}"))
}
