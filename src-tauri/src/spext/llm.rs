//! LLM 后处理之前的检查：服务商有没有配置好。
//!
//! 「听写并校正」是新安装的默认模式，但新用户还没有配置任何 LLM 服务商。没配置好时不发请求
//! （发了也只会等到报错），直接按 Handy 已有的「后处理失败」流程粘贴原文并提示
//! 「已粘贴，未经后处理」，不卡住、不丢字。

use crate::settings::{AppSettings, APPLE_INTELLIGENCE_PROVIDER_ID};
use tauri::AppHandle;

/// 不需要 API 密钥的服务商：本机的 Apple Intelligence，和自定义地址（常是本机的 Ollama 等）。
fn needs_api_key(provider_id: &str) -> bool {
    provider_id != APPLE_INTELLIGENCE_PROVIDER_ID && provider_id != "custom"
}

/// 当前选中的服务商是否配置好了：服务商存在、填了模型、需要密钥的填了密钥。
/// 「本机内置」要这个构建带了推理程序、选的模型已下载。
pub fn provider_ready(settings: &AppSettings) -> bool {
    let Some(provider) = settings.active_post_process_provider() else {
        return false;
    };
    if super::local_llm::is_local(&provider.id) {
        return super::local_llm::ready(settings);
    }
    let has_model = settings
        .post_process_models
        .get(&provider.id)
        .is_some_and(|m| !m.trim().is_empty());
    let has_key = !needs_api_key(&provider.id)
        || settings
            .post_process_api_keys
            .get(&provider.id)
            .is_some_and(|k| !k.trim().is_empty());
    has_model && has_key
}

/// 给模式设置页提示「还没配置 LLM 服务商」用。
#[tauri::command]
#[specta::specta]
pub fn get_llm_ready(app: AppHandle) -> bool {
    provider_ready(&crate::settings::get_settings(&app))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::get_default_settings;

    #[test]
    fn a_fresh_install_has_no_provider_ready() {
        // 新安装默认选 OpenAI，有默认模型但没有密钥
        assert!(!provider_ready(&get_default_settings()));
    }

    #[test]
    fn key_and_model_make_a_provider_ready() {
        let mut settings = get_default_settings();
        let id = settings.post_process_provider_id.clone();
        settings
            .post_process_api_keys
            .insert(id.clone(), "sk-test".into());
        settings
            .post_process_models
            .insert(id.clone(), "gpt-4o-mini".into());
        assert!(provider_ready(&settings));
        settings.post_process_models.insert(id.clone(), " ".into());
        assert!(!provider_ready(&settings));
    }

    #[test]
    fn custom_provider_needs_no_key() {
        let mut settings = get_default_settings();
        settings.post_process_provider_id = "custom".into();
        settings
            .post_process_models
            .insert("custom".into(), "qwen3:8b".into());
        assert!(provider_ready(&settings));
    }

    #[test]
    fn unknown_provider_is_not_ready() {
        let mut settings = get_default_settings();
        settings.post_process_provider_id = "gone".into();
        assert!(!provider_ready(&settings));
    }
}
