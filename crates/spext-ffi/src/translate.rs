//! 翻译：语音翻译（一次请求里校正 + 翻译）和文字翻译（只翻译）的提示词、语言判断、输出检查、长文分段。
//! 流程和桌面端一样（`src-tauri/src/spext/translate.rs`）：
//!
//! 1. [`detect_language`] + [`already_in_target`]：已经是目标语言就只校正（中文走 [`crate::correction`]）。
//! 2. [`voice_translate_request`] / [`text_translate_request`] 组装请求，Swift 在 [`translate_budget_ms`] 内发出去。
//! 3. [`finish_translation`] 检查输出。语音翻译没成且 `llm_answered` 为真时，桌面端会再发一次校正请求。
//!
//! 长文（文字翻译）先 [`split_for_translation`] 分段逐段翻译，再 [`join_translations`] 拼回去。
//! 全是纯函数，任何线程都能调，不阻塞。

use crate::correction::{candidates, ChatRequest, Hint, LlmReply};
use spext_core::translate::{self as core, check, chunk, lang, prompt, Target};

/// 一种内置的目标语言（界面的下拉列表，顺序即界面顺序）。
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct TranslationLanguage {
    /// 存在模式和设置里的代码（`en`、`zh-Hans`……）
    pub code: String,
    /// 写进提示词的名字
    pub prompt_name: String,
}

/// 内置的目标语言。
#[uniffi::export]
pub fn translation_languages() -> Vec<TranslationLanguage> {
    lang::LANGUAGES
        .iter()
        .map(|l| TranslationLanguage {
            code: l.code.to_string(),
            prompt_name: l.prompt_name.to_string(),
        })
        .collect()
}

/// 解析模式 / 设置里存的目标（内置语言的代码、别名，或者用户自己填的语言名）。空串返回 `nil`。
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct TranslationTarget {
    /// 内置语言的代码；用户自己填的语言名时为空
    pub code: Option<String>,
    /// 写进提示词的名字
    pub name: String,
    pub is_chinese: bool,
    /// 中文、日文：分段拼接时不加空格
    pub cjk: bool,
}

fn target(value: &str) -> Result<Target, TranslateError> {
    Target::parse(value).ok_or(TranslateError::EmptyTarget)
}

fn cjk(t: &Target) -> bool {
    matches!(
        t.family(),
        Some(lang::Family::Chinese(_)) | Some(lang::Family::Japanese)
    )
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Error)]
pub enum TranslateError {
    /// 目标语言是空的
    EmptyTarget,
}

impl std::fmt::Display for TranslateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "the translation target is empty")
    }
}

impl std::error::Error for TranslateError {}

/// 解析目标语言。
#[uniffi::export]
pub fn parse_translation_target(value: String) -> Option<TranslationTarget> {
    Target::parse(&value).map(|t| TranslationTarget {
        code: t.code().map(str::to_string),
        name: t.name.clone(),
        is_chinese: t.is_chinese(),
        cjk: cjk(&t),
    })
}

/// 判断一段话是什么语言，返回存进历史的代码：`zh-Hans`、`zh-Hant`、`ja`、`ko`、`en`、`fr`……、`ru`、`und`（看不出）。
#[uniffi::export]
pub fn detect_language(text: String) -> String {
    lang::detect(&text).code().to_string()
}

/// 这段话是不是已经是目标语言（是就不用翻译，只校正）。自己填的语言名永远算「不是」。
#[uniffi::export]
pub fn already_in_target(text: String, target_value: String) -> Result<bool, TranslateError> {
    Ok(lang::already_in(
        lang::detect(&text),
        &target(&target_value)?,
    ))
}

/// 要原样保留的术语：词库里出现在原文中的术语（`lexicon_terms`，见 `Lexicon::latin_terms_in`）
/// + 原文里带数字或大写缩写的词。交给 [`finish_translation`] 检查有没有被翻掉。
#[uniffi::export]
pub fn protected_terms(source: String, lexicon_terms: Vec<String>) -> Vec<String> {
    check::protected_terms(&source, &lexicon_terms)
}

/// 语音翻译的请求（校正 + 翻译）。`transcript` 是规则层结果；`terms` 是词库里出现在原文中的术语，
/// `hints` 是词库的同音候选。
#[uniffi::export]
pub fn voice_translate_request(
    target_value: String,
    transcript: String,
    terms: Vec<String>,
    hints: Vec<Hint>,
) -> Result<ChatRequest, TranslateError> {
    let t = target(&target_value)?;
    let ctx = prompt::TranslateContext {
        terms,
        hints: candidates(hints),
    };
    Ok(prompt::voice(&t, &transcript, &ctx).into())
}

/// 文字翻译的请求（只翻译，保留换行）。
#[uniffi::export]
pub fn text_translate_request(
    target_value: String,
    text: String,
    terms: Vec<String>,
) -> Result<ChatRequest, TranslateError> {
    let t = target(&target_value)?;
    let ctx = prompt::TranslateContext {
        terms,
        hints: Vec::new(),
    };
    Ok(prompt::text(&t, &text, &ctx).into())
}

/// 翻译的结果：成了 `text` 有值；没成 `failure` 是原因代码（`timeout`、`wrong_language`……，见 `Failure::code`）。
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct TranslationOutcome {
    pub text: Option<String>,
    pub failure: Option<String>,
    /// 模型回了话、只是输出不能用（LLM 本身是好的）。语音翻译据此决定要不要再发一次校正请求。
    pub llm_answered: bool,
}

/// 检查一次翻译请求的结果。`source` 是原文，`terms` 是 [`protected_terms`]，`system_prompt` 是这次的系统消息。
/// 目标是中文时再过一遍规则层（全角标点、中英文间距）。
#[uniffi::export]
pub fn finish_translation(
    source: String,
    target_value: String,
    terms: Vec<String>,
    system_prompt: String,
    reply: LlmReply,
) -> Result<TranslationOutcome, TranslateError> {
    let t = target(&target_value)?;
    Ok(
        match core::finish(&source, &t, &terms, &system_prompt, reply.into()) {
            Ok(text) => TranslationOutcome {
                text: Some(text),
                failure: None,
                llm_answered: true,
            },
            Err(f) => TranslationOutcome {
                text: None,
                failure: Some(f.code().to_string()),
                llm_answered: f.llm_answered(),
            },
        },
    )
}

/// 一次翻译请求的时间预算（毫秒）：基础值 + 按原文长度加的，不超过 60 秒。`base_ms` 0 表示用默认值。
#[uniffi::export]
pub fn translate_budget_ms(source: String, base_ms: u64) -> u64 {
    let base = if base_ms == 0 {
        core::DEFAULT_BASE_MS
    } else {
        base_ms
    };
    core::budget(&source, base).as_millis() as u64
}

/// 一段要翻译的文字和它后面原来的分隔（换行、空行）。
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct TranslationPiece {
    pub text: String,
    pub sep: String,
}

/// 文字翻译一次最多处理多少字、每段多少字（和桌面端一样）。
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct TranslationLimits {
    pub max_chars: u64,
    pub chunk_chars: u64,
}

#[uniffi::export]
pub fn translation_limits() -> TranslationLimits {
    TranslationLimits {
        max_chars: core::selection::MAX_CHARS as u64,
        chunk_chars: core::selection::CHUNK_CHARS as u64,
    }
}

/// 长文分段：每段不超过 `max_chars` 个字（先按句子切）。把每段的 `text + sep` 拼起来等于原文。
#[uniffi::export]
pub fn split_for_translation(text: String, max_chars: u64) -> Vec<TranslationPiece> {
    chunk::split(&text, max_chars as usize)
        .into_iter()
        .map(|p| TranslationPiece {
            text: p.text,
            sep: p.sep,
        })
        .collect()
}

/// 把逐段的译文按原来的分隔拼回去。`translations` 和 `pieces` 一一对应。
#[uniffi::export]
pub fn join_translations(
    pieces: Vec<TranslationPiece>,
    translations: Vec<String>,
    target_value: String,
) -> Result<String, TranslateError> {
    let t = target(&target_value)?;
    let pieces: Vec<chunk::Piece> = pieces
        .into_iter()
        .map(|p| chunk::Piece {
            text: p.text,
            sep: p.sep,
        })
        .collect();
    Ok(chunk::join(&pieces, &translations, cjk(&t)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_voice_translation_round_trip() {
        let src = "帮我看一下这个 PR 为什么 CI 没过".to_string();
        assert_eq!(detect_language(src.clone()), "zh-Hans");
        assert!(!already_in_target(src.clone(), "en".into()).unwrap());
        let terms = protected_terms(src.clone(), vec![]);
        assert!(terms.contains(&"PR".to_string()), "{terms:?}");
        let req = voice_translate_request("en".into(), src.clone(), vec![], vec![]).unwrap();
        let ok = finish_translation(
            src.clone(),
            "en".into(),
            terms.clone(),
            req.system.clone(),
            LlmReply::Output {
                text: "Can you check why this PR didn't pass CI?".into(),
            },
        )
        .unwrap();
        assert_eq!(
            ok.text.as_deref(),
            Some("Can you check why this PR didn't pass CI?")
        );
        let wrong = finish_translation(
            src.clone(),
            "en".into(),
            terms,
            req.system,
            LlmReply::Output { text: src },
        )
        .unwrap();
        assert!(wrong.text.is_none());
        assert!(wrong.llm_answered);
    }

    #[test]
    fn long_text_splits_and_joins() {
        let text = "第一句话。第二句话。\n\n第三段。".to_string();
        let pieces = split_for_translation(text.clone(), 6);
        let back: String = pieces
            .iter()
            .map(|p| format!("{}{}", p.text, p.sep))
            .collect();
        assert_eq!(back, text);
        let joined = join_translations(
            pieces.clone(),
            pieces.iter().map(|p| p.text.clone()).collect(),
            "zh-Hans".into(),
        )
        .unwrap();
        assert_eq!(joined, text);
        assert!(parse_translation_target("".into()).is_none());
        assert!(translate_budget_ms("hello".into(), 0) >= 1000);
    }
}
