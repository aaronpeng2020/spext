//! SPEXT 面向中英混说用户的默认设置。
//!
//! 只作用于全新安装：设置文件里还没有 `settings` 时，`settings::get_settings`
//! 在写入默认设置前调用 [`apply_new_install_defaults`]。已有设置文件的用户一项都不改。
//!
//! 依据阶段 0 的评测（docs/phase0/asr-eval.md）：Qwen3-ASR 在中英混说上强制中文
//! （`-l zh`）比自动检测语种略好，英文词照样能出；Whisper 自动检测会把中文整句翻成英文。

use crate::settings::{AppSettings, ChineseScript};

/// 新安装默认的识别语言。传给推理引擎就是 transcribe.cpp 的 `-l zh`。
pub const DEFAULT_LANGUAGE: &str = "zh";

/// 把全新安装的默认设置改成面向中英混说用户：识别语言中文，输出简体。
///
/// 系统语言里有繁体中文时，上游已经按系统选了繁体（`default_chinese_script`），保留它；
/// 只有在上游没有判断出来（「按原样输出」）时改成简体。
pub fn apply_new_install_defaults(settings: &mut AppSettings) {
    settings.selected_language = DEFAULT_LANGUAGE.to_string();
    if settings.chinese_script == ChineseScript::AsTranscribed {
        settings.chinese_script = ChineseScript::Simplified;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::managers::model::effective_language;
    use crate::settings::get_default_settings;

    /// Qwen3-ASR 在目录里登记的语言（两个尺寸一样）。
    fn qwen3_asr_languages() -> Vec<String> {
        let catalog: serde_json::Value =
            serde_json::from_str(include_str!("../catalog/catalog.json")).unwrap();
        let model = catalog["models"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["id"] == "Qwen3-ASR-1.7B")
            .expect("Qwen3-ASR-1.7B in catalog");
        model["languages"]
            .as_array()
            .unwrap()
            .iter()
            .map(|l| l.as_str().unwrap().to_string())
            .collect()
    }

    #[test]
    fn new_install_defaults_to_chinese_and_simplified() {
        let mut settings = get_default_settings();
        settings.chinese_script = ChineseScript::AsTranscribed;
        apply_new_install_defaults(&mut settings);
        assert_eq!(settings.selected_language, "zh");
        assert_eq!(settings.chinese_script, ChineseScript::Simplified);
    }

    #[test]
    fn keeps_a_traditional_script_guessed_from_the_system() {
        let mut settings = get_default_settings();
        settings.chinese_script = ChineseScript::TraditionalTw;
        apply_new_install_defaults(&mut settings);
        assert_eq!(settings.chinese_script, ChineseScript::TraditionalTw);
    }

    /// 默认设置传到 Qwen3-ASR 时，语言是 `zh`（不是 `auto`），也就是评测里的 `-l zh`。
    #[test]
    fn qwen3_asr_gets_forced_chinese() {
        let mut settings = get_default_settings();
        apply_new_install_defaults(&mut settings);
        let languages = qwen3_asr_languages();
        for spoken in [vec![], vec!["zh".to_string(), "en".to_string()]] {
            assert_eq!(
                effective_language(&settings.selected_language, &spoken, &languages, true),
                "zh"
            );
        }
    }

    /// 上游的默认值本身不变（重置某一项设置时回到上游的默认）。
    #[test]
    fn upstream_defaults_are_untouched() {
        assert_eq!(get_default_settings().selected_language, "auto");
    }
}
