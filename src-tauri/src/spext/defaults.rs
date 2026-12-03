//! SPEXT 面向中英混说用户的默认设置。
//!
//! 只作用于全新安装：设置文件里还没有 `settings` 时，`settings::get_settings`
//! 在写入默认设置前调用 [`apply_new_install_defaults`]。已有设置文件的用户一项都不改。
//!
//! 依据阶段 0 的评测（docs/phase0/asr-eval.md）：Qwen3-ASR 在中英混说上强制中文
//! （`-l zh`）比自动检测语种略好，英文词照样能出；Whisper 自动检测会把中文整句翻成英文。

use crate::settings::{AppSettings, ChineseScript, LLMPrompt};

/// 新安装默认的识别语言。传给推理引擎就是 transcribe.cpp 的 `-l zh`。
pub const DEFAULT_LANGUAGE: &str = "zh";

/// SPEXT 自带的校正提示词，新安装时加进 Handy 的提示词列表并选中，「听写并校正」模式用它。
/// 内容是 `spext_core::prompt::DEFAULT_RULES`（作为系统消息，原文由 spext-core 包进用户消息），
/// 选中它时后处理走 `spext::correction` 的流水线（时间预算、输出检查、退回）。
pub const CORRECT_PROMPT_ID: &str = "spext_correct_zh";
const CORRECT_PROMPT_NAME: &str = "中英混说校正（SPEXT）";
const CORRECT_PROMPT: &str = spext_core::prompt::DEFAULT_RULES;

/// 新安装两个默认模式的快捷键（`transcribe`「听写」、`transcribe_with_post_process`「听写并校正」）。
///
/// macOS 沿用 Handy 的默认（⌥Space、⌥⇧Space），不改。
/// Windows 上 Handy 默认的 Ctrl+Space 是中文输入法「打开/关闭输入法」的键，全局注册会把它抢走；
/// Alt+Space 打开窗口系统菜单、Alt+Shift 切换输入语言、Win+H 是系统语音输入，都避开。
#[cfg(target_os = "windows")]
pub const WINDOWS_SHORTCUTS: [(&str, &str); 2] = [
    ("transcribe", "ctrl+shift+space"),
    ("transcribe_with_post_process", "ctrl+alt+space"),
];

/// 把全新安装的默认设置改成面向中英混说用户：识别语言中文，输出简体。
///
/// 系统语言里有繁体中文时，上游已经按系统选了繁体（`default_chinese_script`），保留它；
/// 只有在上游没有判断出来（「按原样输出」）时改成简体。
///
/// 另外为两个默认模式准备好：打开 LLM 后处理总开关（「后处理」页可见、「听写并校正」可用），
/// 加入并选中 SPEXT 的校正提示词；Windows 上换掉和中文输入法冲突的默认快捷键。
/// 模式本身在第一次读取时由 `spext::modes` 按这些设置生成。
pub fn apply_new_install_defaults(settings: &mut AppSettings) {
    settings.selected_language = DEFAULT_LANGUAGE.to_string();
    if settings.chinese_script == ChineseScript::AsTranscribed {
        settings.chinese_script = ChineseScript::Simplified;
    }

    settings.post_process_enabled = true;
    if !settings
        .post_process_prompts
        .iter()
        .any(|p| p.id == CORRECT_PROMPT_ID)
    {
        settings.post_process_prompts.push(LLMPrompt {
            id: CORRECT_PROMPT_ID.to_string(),
            name: CORRECT_PROMPT_NAME.to_string(),
            prompt: CORRECT_PROMPT.to_string(),
        });
    }
    settings.post_process_selected_prompt_id = Some(CORRECT_PROMPT_ID.to_string());

    // 「说中文出英文」翻译模式的快捷键（模式由 `modes::modes_from_settings` 按这个 binding 生成）
    crate::spext::translate::add_new_install_binding(settings);

    crate::spext::overlay::apply_new_install_default(settings);
    crate::spext::retention::apply_new_install_default(settings);

    #[cfg(target_os = "windows")]
    for (id, shortcut) in WINDOWS_SHORTCUTS {
        if let Some(binding) = settings.bindings.get_mut(id) {
            binding.default_binding = shortcut.to_string();
            binding.current_binding = shortcut.to_string();
        }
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
        let defaults = get_default_settings();
        assert_eq!(defaults.selected_language, "auto");
        assert!(!defaults.post_process_enabled);
        assert!(defaults
            .post_process_prompts
            .iter()
            .all(|p| p.id != CORRECT_PROMPT_ID));
    }

    /// 新安装：两个默认模式，「听写」原样输出，「听写并校正」开 LLM 后处理、用 SPEXT 的提示词。
    #[test]
    fn new_install_has_dictate_and_correct_modes() {
        use crate::spext::modes::{self, CORRECT_ID, DICTATE_ID};
        let mut settings = get_default_settings();
        settings.app_language = "zh-Hans-CN".into();
        apply_new_install_defaults(&mut settings);
        apply_new_install_defaults(&mut settings); // 重复调用不重复加提示词
        assert_eq!(
            settings
                .post_process_prompts
                .iter()
                .filter(|p| p.id == CORRECT_PROMPT_ID)
                .count(),
            1
        );
        let prompt = &settings
            .post_process_prompts
            .iter()
            .find(|p| p.id == CORRECT_PROMPT_ID)
            .unwrap()
            .prompt;
        assert_eq!(prompt, spext_core::prompt::DEFAULT_RULES);

        let all = modes::modes_from_settings(&settings, 0);
        let names: Vec<_> = all
            .iter()
            .map(|m| (m.id.as_str(), m.name.as_str()))
            .collect();
        assert_eq!(
            names,
            vec![
                (DICTATE_ID, "听写"),
                (CORRECT_ID, "听写并校正"),
                (crate::spext::translate::DEFAULT_MODE_ID, "说中文出英文"),
            ]
        );
        let translate = modes::session_in(
            &all,
            &settings,
            crate::spext::translate::DEFAULT_MODE_ID,
            false,
        );
        assert!(translate.post_process);
        assert_eq!(translate.prompt_id.as_deref(), Some("spext_translate:en"));
        assert!(modes::binding_active_in(
            &all,
            &settings,
            crate::spext::translate::DEFAULT_MODE_ID
        ));
        assert!(all.iter().all(|m| m.enabled));
        assert!(modes::binding_active_in(&all, &settings, DICTATE_ID));
        assert!(modes::binding_active_in(&all, &settings, CORRECT_ID));

        let dictate = modes::session_in(&all, &settings, DICTATE_ID, false);
        assert!(!dictate.post_process);
        let correct = modes::session_in(&all, &settings, CORRECT_ID, true);
        assert!(correct.post_process);
        let used = modes::with_prompt(settings.clone(), correct.prompt_id.as_deref());
        assert_eq!(
            used.post_process_selected_prompt_id.as_deref(),
            Some(CORRECT_PROMPT_ID)
        );
        // 没配置 LLM 服务商：不发请求，按后处理失败的流程原样粘贴并提示
        assert!(!crate::spext::llm::provider_ready(&used));
    }

    /// 默认快捷键两种键盘实现都能注册，两个模式之间、和取消键都不冲突。
    #[test]
    fn default_shortcuts_are_valid_and_distinct() {
        use crate::shortcut::{handy_keys, tauri_impl};
        let mut settings = get_default_settings();
        apply_new_install_defaults(&mut settings);
        let mut ids = vec!["transcribe", "transcribe_with_post_process", "cancel"];
        // SPEXT 自己的快捷键：粘贴原文、修正上一句、语音翻译模式、文字翻译
        ids.extend([
            crate::spext::undo::BINDING_ID,
            crate::spext::fix::BINDING_ID,
            crate::spext::translate::DEFAULT_MODE_ID,
            crate::spext::translate_text::BINDING_ID,
        ]);
        let shortcuts: Vec<String> = ids
            .iter()
            .map(|id| settings.bindings[*id].current_binding.clone())
            .collect();
        for shortcut in shortcuts.iter().filter(|s| s.as_str() != shortcuts[2]) {
            assert_eq!(
                tauri_impl::validate_shortcut(shortcut),
                Ok(()),
                "{shortcut}"
            );
            assert_eq!(
                handy_keys::validate_shortcut(shortcut),
                Ok(()),
                "{shortcut}"
            );
            // 重置快捷键时回到的也是它
            assert!(settings
                .bindings
                .values()
                .any(|b| &b.default_binding == shortcut));
        }
        for (i, a) in shortcuts.iter().enumerate() {
            for b in &shortcuts[i + 1..] {
                assert!(!crate::spext::hotkeys::same_combo(a, b), "{a} vs {b}");
            }
        }
        #[cfg(target_os = "macos")]
        {
            assert_eq!(shortcuts[..2], ["option+space", "option+shift+space"]);
            assert_eq!(shortcuts[5..], ["option+shift+t", "option+shift+s"]);
        }
        #[cfg(target_os = "windows")]
        {
            assert_eq!(shortcuts[..2], ["ctrl+shift+space", "ctrl+alt+space"]);
            assert_eq!(shortcuts[5..], ["ctrl+alt+shift+t", "ctrl+alt+shift+s"]);
            // 不抢中文输入法的 Ctrl+Space
            assert!(shortcuts
                .iter()
                .all(|s| !crate::spext::hotkeys::same_combo(s, "ctrl+space")));
        }
    }
}
