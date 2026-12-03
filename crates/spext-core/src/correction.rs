//! 把 LLM 的结果（或失败）变成最终要粘贴的文本和这次校正的状态。
//!
//! 调用方负责发请求和计时（时间预算、超时），这里只做判断：
//! 拿到输出就过 [`check::check`]，能用就再过一遍规则层（统一标点和空格），不能用或没拿到输出
//! 就退回规则层结果，并给出原因。任何情况下都有文本可粘贴，不会丢字。

use crate::check::{self, Rejection};
use crate::rules::{self, RuleOptions};

/// LLM 这一步的结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LlmResult {
    Output(String),
    /// 超过时间预算。
    Timeout,
    /// 请求失败（网络、服务商报错、没有内容）。
    Failed,
    /// 没配置服务商（没选、没填模型、缺 API 密钥）。
    NotConfigured,
}

/// 退回规则层结果的原因，存进历史。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FallbackReason {
    NotConfigured,
    Timeout,
    RequestFailed,
    Empty,
    LooksLikeReply,
    DroppedEnglish,
    LengthMismatch,
    Rewritten,
}

impl FallbackReason {
    pub const ALL: [FallbackReason; 8] = [
        Self::NotConfigured,
        Self::Timeout,
        Self::RequestFailed,
        Self::Empty,
        Self::LooksLikeReply,
        Self::DroppedEnglish,
        Self::LengthMismatch,
        Self::Rewritten,
    ];

    /// 存储和界面翻译用的代码。改了要同步改 `src/spext/locales` 里的 `spext.correction.reason.*`。
    pub fn code(self) -> &'static str {
        match self {
            Self::NotConfigured => "not_configured",
            Self::Timeout => "timeout",
            Self::RequestFailed => "request_failed",
            Self::Empty => "empty",
            Self::LooksLikeReply => "looks_like_reply",
            Self::DroppedEnglish => "dropped_english",
            Self::LengthMismatch => "length_mismatch",
            Self::Rewritten => "rewritten",
        }
    }

    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|r| r.code() == code)
    }
}

impl From<Rejection> for FallbackReason {
    fn from(r: Rejection) -> Self {
        match r {
            Rejection::Empty => Self::Empty,
            Rejection::LooksLikeReply => Self::LooksLikeReply,
            Rejection::DroppedEnglish => Self::DroppedEnglish,
            Rejection::LengthMismatch => Self::LengthMismatch,
            Rejection::Rewritten => Self::Rewritten,
        }
    }
}

/// 这次校正怎样了。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// 用了 LLM 的输出，和规则层结果不同。
    Corrected,
    /// LLM 的输出和规则层结果一样（原文本来就没问题）。
    Unchanged,
    /// 退回了规则层结果。
    Fallback(FallbackReason),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    /// 要粘贴的文本。
    pub text: String,
    pub status: Status,
}

/// `rule_text` 是规则层结果（也是送去校正的文本），`prompt` 是这次请求的系统消息（见 [`check::check`]）。
pub fn finish(rule_text: &str, prompt: &str, llm: LlmResult) -> Outcome {
    let fallback = |reason| Outcome {
        text: rule_text.to_string(),
        status: Status::Fallback(reason),
    };
    match llm {
        LlmResult::NotConfigured => fallback(FallbackReason::NotConfigured),
        LlmResult::Timeout => fallback(FallbackReason::Timeout),
        LlmResult::Failed => fallback(FallbackReason::RequestFailed),
        LlmResult::Output(output) => match check::check(rule_text, &output, prompt) {
            Err(rejection) => fallback(rejection.into()),
            Ok(cleaned) => {
                // 模型的标点和空格习惯不一，统一过一遍规则层（口头禅已经由模型决定，不再删）
                let text = rules::apply(
                    &cleaned,
                    &RuleOptions {
                        remove_fillers: false,
                    },
                );
                let status = if text == rule_text {
                    Status::Unchanged
                } else {
                    Status::Corrected
                };
                Outcome { text, status }
            }
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RULE_TEXT: &str = "我们明天，不对，后天下午三点开会";

    #[test]
    fn uses_a_good_output_and_normalizes_it() {
        let out = finish(
            RULE_TEXT,
            "",
            LlmResult::Output("我们后天下午三点开会.".into()),
        );
        assert_eq!(out.text, "我们后天下午三点开会。");
        assert_eq!(out.status, Status::Corrected);

        let out = finish("用Python写", "", LlmResult::Output("用Python写。".into()));
        assert_eq!(out.text, "用 Python 写。");
    }

    #[test]
    fn same_text_is_unchanged() {
        let out = finish(
            "今天天气不错。",
            "",
            LlmResult::Output("今天天气不错。".into()),
        );
        assert_eq!(out.status, Status::Unchanged);
    }

    #[test]
    fn every_failure_falls_back_to_the_rule_text() {
        let cases = [
            (LlmResult::NotConfigured, FallbackReason::NotConfigured),
            (LlmResult::Timeout, FallbackReason::Timeout),
            (LlmResult::Failed, FallbackReason::RequestFailed),
            (LlmResult::Output("".into()), FallbackReason::Empty),
            (
                LlmResult::Output("以下是修改后的文本：我们后天下午三点开会。".into()),
                FallbackReason::LooksLikeReply,
            ),
            (
                LlmResult::Output("好。".into()),
                FallbackReason::LengthMismatch,
            ),
        ];
        for (llm, reason) in cases {
            let out = finish(RULE_TEXT, "", llm);
            assert_eq!(out.text, RULE_TEXT);
            assert_eq!(out.status, Status::Fallback(reason));
        }
    }

    #[test]
    fn reason_codes_round_trip() {
        for r in FallbackReason::ALL {
            assert_eq!(FallbackReason::from_code(r.code()), Some(r));
        }
        assert_eq!(FallbackReason::from_code("nope"), None);
    }
}
