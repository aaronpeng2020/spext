//! 校正：规则层 → 组装请求（Swift 发给 OpenAI 兼容端点）→ 检查输出、能用就用、不能用退回规则层结果。
//! 流程和桌面端一样（`src-tauri/src/spext/correction.rs`），都是纯函数，任何线程都能调，不阻塞。

use spext_core::correction::{self, FallbackReason, LlmResult, Status};
use spext_core::lexicon::index::{Candidate, Relation};
use spext_core::prompt::{self, PromptContext};
use spext_core::rules::{self, RuleOptions};

/// 一次对话请求：交给 OpenAI 兼容接口就是 `[{"role":"system"},{"role":"user"}]` 两条消息。
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ChatRequest {
    pub system: String,
    pub user: String,
}

impl From<spext_core::prompt::CorrectionRequest> for ChatRequest {
    fn from(r: spext_core::prompt::CorrectionRequest) -> Self {
        Self {
            system: r.system,
            user: r.user,
        }
    }
}

/// 读音关系（同音候选）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum HintRelation {
    /// 无声调拼音相同
    Homophone,
    /// 有一个字只是近音（z/zh 之类）
    NearHomophone,
    /// 读音不同，但有「错词 → 对词」的改正记录
    Corrected,
}

/// 个人词库给出的一条同音 / 近音候选（[`crate::lexicon::Lexicon::hints`]），原样交给
/// [`build_correction_request`]、[`crate::translate::voice_translate_request`]。
/// `start`、`end` 是原文里的 **UTF-8 字节** 位置。
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Hint {
    pub start: u64,
    pub end: u64,
    pub original: String,
    pub suggestion: String,
    pub relation: HintRelation,
    pub tone_exact: bool,
    pub uses: u64,
    pub original_uses: u64,
    pub corrected: u64,
    pub original_common: bool,
    pub rejected: u64,
    pub score: f64,
}

impl From<Candidate> for Hint {
    fn from(c: Candidate) -> Self {
        Self {
            start: c.start as u64,
            end: c.end as u64,
            original: c.original,
            suggestion: c.suggestion,
            relation: match c.relation {
                Relation::Homophone => HintRelation::Homophone,
                Relation::NearHomophone => HintRelation::NearHomophone,
                Relation::Corrected => HintRelation::Corrected,
            },
            tone_exact: c.tone_exact,
            uses: c.uses,
            original_uses: c.original_uses,
            corrected: c.corrected,
            original_common: c.original_common,
            rejected: c.rejected,
            score: c.score,
        }
    }
}

impl From<Hint> for Candidate {
    fn from(h: Hint) -> Self {
        Self {
            start: h.start as usize,
            end: h.end as usize,
            original: h.original,
            suggestion: h.suggestion,
            relation: match h.relation {
                HintRelation::Homophone => Relation::Homophone,
                HintRelation::NearHomophone => Relation::NearHomophone,
                HintRelation::Corrected => Relation::Corrected,
            },
            tone_exact: h.tone_exact,
            uses: h.uses,
            original_uses: h.original_uses,
            corrected: h.corrected,
            original_common: h.original_common,
            rejected: h.rejected,
            score: h.score,
        }
    }
}

pub(crate) fn candidates(hints: Vec<Hint>) -> Vec<Candidate> {
    hints.into_iter().map(Candidate::from).collect()
}

/// LLM 这一步的结果（Swift 发完请求后交回来）。
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum LlmReply {
    /// 拿到了模型的输出（`choices[0].message.content`）
    Output { text: String },
    /// 超过时间预算
    Timeout,
    /// 请求失败（网络、服务商报错、没有内容）
    Failed,
    /// 没配置服务商（没选、没填模型、缺 API 密钥）
    NotConfigured,
}

impl From<LlmReply> for LlmResult {
    fn from(r: LlmReply) -> Self {
        match r {
            LlmReply::Output { text } => LlmResult::Output(text),
            LlmReply::Timeout => LlmResult::Timeout,
            LlmReply::Failed => LlmResult::Failed,
            LlmReply::NotConfigured => LlmResult::NotConfigured,
        }
    }
}

/// 这次校正的结果。`status`、`reason` 原样存进历史（`HistoryCorrection`），桌面端能显示。
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CorrectionOutcome {
    /// 要粘贴的文本
    pub text: String,
    /// `corrected`（用了 LLM 的输出）、`unchanged`（LLM 没改）、`fallback`（退回了规则层结果）
    pub status: String,
    /// 退回的原因（`timeout`、`looks_like_reply`……，见 `FallbackReason::code`），没退回时为空
    pub reason: Option<String>,
}

/// 规则层整理（中文口头禅 → 标点规范化 → 中英文间距 → 首尾清理）。识别结果先过这一步，结果叫「规则层结果」。
#[uniffi::export]
pub fn apply_rules(text: String, remove_fillers: bool) -> String {
    rules::apply(&text, &RuleOptions { remove_fillers })
}

/// 默认的校正规则（系统消息）。用户没改过提示词时 [`build_correction_request`] 的 `rules` 传空串即可。
#[uniffi::export]
pub fn default_correction_rules() -> String {
    prompt::DEFAULT_RULES.to_string()
}

/// 组装校正请求。`rules` 为空时用默认规则；`hints` 是词库给的同音候选（没有就传空数组，请求和 M1 一样）。
#[uniffi::export]
pub fn build_correction_request(
    rules: String,
    transcript: String,
    hints: Vec<Hint>,
) -> ChatRequest {
    let context = PromptContext {
        hints: candidates(hints),
    };
    prompt::build(&rules, &transcript, &context).into()
}

/// 检查 LLM 的结果，给出最终要粘贴的文本。`rule_text` 是规则层结果（也是送去校正的文本），
/// `system_prompt` 是这次请求的系统消息（[`ChatRequest::system`]，用来认出模型照抄了规则）。
#[uniffi::export]
pub fn finish_correction(
    rule_text: String,
    system_prompt: String,
    reply: LlmReply,
) -> CorrectionOutcome {
    let outcome = correction::finish(&rule_text, &system_prompt, reply.into());
    let (status, reason) = match outcome.status {
        Status::Corrected => ("corrected", None),
        Status::Unchanged => ("unchanged", None),
        Status::Fallback(r) => ("fallback", Some(r.code().to_string())),
    };
    CorrectionOutcome {
        text: outcome.text,
        status: status.to_string(),
        reason,
    }
}

/// 所有退回原因的代码（界面做翻译表用）。
#[uniffi::export]
pub fn correction_fallback_reasons() -> Vec<String> {
    FallbackReason::ALL
        .iter()
        .map(|r| r.code().to_string())
        .collect()
}

/// 「粘贴原文」：怎样把刚粘贴的 `pasted` 换回 `original`（键盘里用 `deleteBackward` 和 `insertText`）。
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct UndoPlan {
    /// 按几次退格（按字形计，一个汉字、一个 emoji 各一次）
    pub backspaces: u64,
    /// 退格后插入的文本；为空表示不用插入
    pub insert: Option<String>,
}

/// 两段一样时返回 `nil`。`trailing_space`：粘贴时末尾加了空格。
#[uniffi::export]
pub fn undo_plan(pasted: String, original: String, trailing_space: bool) -> Option<UndoPlan> {
    spext_core::undo::plan(&pasted, &original, trailing_space).map(|p| UndoPlan {
        backspaces: p.backspaces as u64,
        insert: p.insert,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reply_is_checked_and_a_bad_one_falls_back() {
        let rule = apply_rules("嗯那个我们明天开会".into(), true);
        let req = build_correction_request(String::new(), rule.clone(), vec![]);
        assert!(req.user.contains(&rule));
        let ok = finish_correction(
            rule.clone(),
            req.system.clone(),
            LlmReply::Output {
                text: "我们明天开会。".into(),
            },
        );
        assert_eq!(ok.status, "corrected");
        let bad = finish_correction(
            rule.clone(),
            req.system.clone(),
            LlmReply::Output {
                text: "以下是修改后的文字：我们明天开会。".into(),
            },
        );
        assert_eq!(bad.status, "fallback");
        assert_eq!(bad.reason.as_deref(), Some("looks_like_reply"));
        assert_eq!(bad.text, rule);
        let timeout = finish_correction(rule.clone(), req.system, LlmReply::Timeout);
        assert_eq!(timeout.reason.as_deref(), Some("timeout"));
    }

    #[test]
    fn hints_round_trip_into_the_prompt() {
        let text = "这个会画太长了".to_string();
        let start = text.find("会画").unwrap() as u64;
        let hint = Hint {
            start,
            end: start + "会画".len() as u64,
            original: "会画".into(),
            suggestion: "会话".into(),
            relation: HintRelation::Homophone,
            tone_exact: true,
            uses: 3,
            original_uses: 0,
            corrected: 1,
            original_common: false,
            rejected: 0,
            score: 1.0,
        };
        let req = build_correction_request(String::new(), text, vec![hint]);
        assert!(req.user.starts_with("<hints>"), "{}", req.user);
        assert!(req.system.ends_with(spext_core::prompt::HINT_RULES));
    }

    #[test]
    fn undo_backspaces_only_the_differing_tail() {
        let p = undo_plan("我们周四开会。".into(), "我们周三开会".into(), false).unwrap();
        assert_eq!(p.backspaces, 4);
        assert_eq!(p.insert.as_deref(), Some("三开会"));
        assert!(undo_plan("a".into(), "a".into(), true).is_none());
    }
}
