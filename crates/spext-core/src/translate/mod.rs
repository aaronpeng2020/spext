//! 翻译（M4，设计见 docs/m4.md）：语音翻译（一次 LLM 调用里校正 + 翻译）和文字翻译（选中文字替换成译文）。
//!
//! 和校正一样，这里不发请求：调用方组装好 [`prompt::voice`] / [`prompt::text`] 的请求，在
//! [`budget`] 给的时间内拿到 LLM 的结果，交给 [`finish`] 检查（[`check::check`]）。文字翻译的
//! 「读选区 → 翻译 → 再确认 → 替换」流程在 [`selection`]，平台只实现读写选区的 trait。

pub mod check;
pub mod chunk;
pub mod lang;
pub mod prompt;
pub mod selection;

pub use lang::{detect, Detected, Target};

use crate::correction::LlmResult;
use crate::rules::{self, RuleOptions};
use std::time::Duration;

/// 翻译没成的原因（存进历史、决定提示）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    NotConfigured,
    Timeout,
    RequestFailed,
    Empty,
    LooksLikeReply,
    EchoedSource,
    WrongLanguage,
    LengthMismatch,
    DroppedTerms,
    /// 翻译服务不支持这种目标语言（自建服务，见 [`crate::gateway::language_id`]）。
    UnsupportedLanguage,
}

impl Failure {
    pub const ALL: [Failure; 10] = [
        Self::NotConfigured,
        Self::Timeout,
        Self::RequestFailed,
        Self::Empty,
        Self::LooksLikeReply,
        Self::EchoedSource,
        Self::WrongLanguage,
        Self::LengthMismatch,
        Self::DroppedTerms,
        Self::UnsupportedLanguage,
    ];

    /// 存储和界面翻译用的代码。改了要同步改 `src/spext/locales` 里的 `spext.translate.reason.*`。
    pub fn code(self) -> &'static str {
        match self {
            Self::NotConfigured => "not_configured",
            Self::Timeout => "timeout",
            Self::RequestFailed => "request_failed",
            Self::Empty => "empty",
            Self::LooksLikeReply => "looks_like_reply",
            Self::EchoedSource => "echoed_source",
            Self::WrongLanguage => "wrong_language",
            Self::LengthMismatch => "length_mismatch",
            Self::DroppedTerms => "dropped_terms",
            Self::UnsupportedLanguage => "unsupported_language",
        }
    }

    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|f| f.code() == code)
    }

    /// 模型回了话、只是这次的输出不能用（LLM 本身是好的）。语音翻译据此决定要不要再发一次校正请求。
    pub fn llm_answered(self) -> bool {
        !matches!(
            self,
            Self::NotConfigured | Self::Timeout | Self::RequestFailed | Self::UnsupportedLanguage
        )
    }
}

impl From<check::Rejection> for Failure {
    fn from(r: check::Rejection) -> Self {
        match r {
            check::Rejection::Empty => Self::Empty,
            check::Rejection::LooksLikeReply => Self::LooksLikeReply,
            check::Rejection::EchoedSource => Self::EchoedSource,
            check::Rejection::WrongLanguage => Self::WrongLanguage,
            check::Rejection::LengthMismatch => Self::LengthMismatch,
            check::Rejection::DroppedTerms => Self::DroppedTerms,
        }
    }
}

/// 把一次翻译请求的结果变成可以粘贴的译文。`terms` 见 [`check::protected_terms`]，
/// `prompt` 是这次的系统消息。
pub fn finish(
    source: &str,
    target: &Target,
    terms: &[String],
    prompt: &str,
    llm: LlmResult,
) -> Result<String, Failure> {
    let output = match llm {
        LlmResult::NotConfigured => return Err(Failure::NotConfigured),
        LlmResult::Timeout => return Err(Failure::Timeout),
        LlmResult::Failed => return Err(Failure::RequestFailed),
        LlmResult::Output(o) => o,
    };
    let text = check::check(source, &output, target, terms, prompt)?;
    Ok(normalize(&text, target, terms))
}

/// 统一译文的写法：术语照词库；目标是中文时再过一遍规则层（全角标点、中英文间距），其他语言不动。
pub fn normalize(text: &str, target: &Target, terms: &[String]) -> String {
    let text = check::canonical_terms(text, terms);
    if target.is_chinese() {
        rules::apply(
            &text,
            &RuleOptions {
                remove_fillers: false,
            },
        )
    } else {
        text
    }
}

/// 时间预算的默认基础值（毫秒）和每个语义单位加多少。按 docs/m4.md「评测结果」里 4B 的实测延迟定。
pub const DEFAULT_BASE_MS: u64 = 3_000;
pub const PER_UNIT_MS: f64 = 40.0;
pub const MIN_BASE_MS: u64 = 1_000;
pub const MAX_BASE_MS: u64 = 30_000;
/// 一次请求最多等多久（长文每一段各算各的）。
pub const MAX_BUDGET_MS: u64 = 60_000;

/// 一次翻译请求的时间预算：基础值 + 每单位毫秒 × 原文的语义单位，不超过 [`MAX_BUDGET_MS`]。
pub fn budget(source: &str, base_ms: u64) -> Duration {
    let base = base_ms.clamp(MIN_BASE_MS, MAX_BASE_MS);
    let extra = (lang::units(source) * PER_UNIT_MS) as u64;
    Duration::from_millis((base + extra).min(MAX_BUDGET_MS))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finish_checks_and_normalizes() {
        let en = Target::parse("en").unwrap();
        let terms = vec!["SPEXT".to_string()];
        assert_eq!(
            finish(
                "用 SPEXT 开会",
                &en,
                &terms,
                "",
                LlmResult::Output("Meet with Spext.".into())
            ),
            Ok("Meet with SPEXT.".to_string())
        );
        let zh = Target::parse("zh-Hans").unwrap();
        assert_eq!(
            finish(
                "Run the CI again, ok?",
                &zh,
                &[],
                "",
                LlmResult::Output("再跑一次CI,好吗?".into())
            ),
            Ok("再跑一次 CI，好吗？".to_string())
        );
        assert_eq!(
            finish("你好", &en, &[], "", LlmResult::Timeout),
            Err(Failure::Timeout)
        );
        assert_eq!(
            finish("你好", &en, &[], "", LlmResult::Output("你好".into())),
            Err(Failure::WrongLanguage)
        );
    }

    #[test]
    fn codes_round_trip_and_know_who_failed() {
        for f in Failure::ALL {
            assert_eq!(Failure::from_code(f.code()), Some(f));
        }
        assert!(!Failure::Timeout.llm_answered());
        assert!(Failure::WrongLanguage.llm_answered());
    }

    #[test]
    fn budget_grows_with_length() {
        assert_eq!(budget("", 3000), Duration::from_millis(3000));
        assert!(budget(&"字".repeat(100), 3000) > budget("你好", 3000));
        assert_eq!(
            budget(&"字".repeat(100_000), 3000),
            Duration::from_millis(MAX_BUDGET_MS)
        );
        assert_eq!(budget("", 10), Duration::from_millis(MIN_BASE_MS));
    }
}
