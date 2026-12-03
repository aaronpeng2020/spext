//! 打字时的联想补全（M3 工作包 1，设计见 docs/m3.md）：续写引擎的纯逻辑部分。
//!
//! 不依赖 Tauri、不做网络请求。一次联想的流程（调用方 `src-tauri/src/spext/autocomplete.rs`）：
//!
//! 1. [`window::split`]：光标前的文字截成一个窗口（起点按句子边界对齐、成块移动，前缀缓存才稳），
//!    结尾没打完的英文单词和空白拆出来（[`window::Window::partial`]），续写必须以它开头。
//! 2. [`retrieve::Retriever::query`]：从历史和词库里只取和当前前文相关的几句、几个词。
//! 3. [`prompt::build`]：个人化提示 + 窗口，交给基座模型续写。
//! 4. [`clean::clean`]：只取一行、去掉复读、截到一句或一个短语、挡掉疑问腔 / 指令腔 / 格式串台 / 编造日期、
//!    补中英文空格。
//! 5. [`confidence`]：只算实际显示的那部分的 token 几何平均概率，低于门槛不显示。
//! 6. [`words::split_words`]：「一次接受一个词」的切分。

pub mod assist;
pub mod clean;
pub mod prompt;
pub mod retrieve;
pub mod window;
pub mod words;

use serde::{Deserialize, Serialize};

/// 默认的置信度门槛（显示部分的 token 几何平均概率）。
/// 阶段 0：Qwen3.5-2B Q4 设 0.3 时 40 条显示 15 条，好用 11、一般 4、不能用 0（docs/phase0/autocomplete-prototype.md 1.4）。
pub const DEFAULT_THRESHOLD: f32 = 0.3;

/// 灰字最多几个「字」（汉字、英文词各算 1，标点不算）。和阶段 0 的显示规则一样。
pub const MAX_UNITS: usize = 12;

/// 为什么不显示。调试命令和评测里按代码统计。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HideReason {
    // ---- 清理和门槛（spext-core）
    /// 清理后什么都不剩（模型直接换行、只有标点或空白）
    Empty,
    /// 复读前文
    Repeat,
    /// 把陈述续成了疑问
    Question,
    /// 冒出给 AI 下指令的话
    Instruction,
    /// markdown 之类的格式记号串进来
    Format,
    /// 编造的日期、时间
    Invented,
    /// 续写没有以用户打了一半的单词开头
    PartialMismatch,
    /// 没把握：显示部分的平均概率低于门槛
    LowConfidence,
    // ---- 引擎（src-tauri）
    /// 联想关着
    Disabled,
    /// 光标前没有文字
    EmptyContext,
    /// 光标后面同一行还有文字（不在一句话中间插入）
    CursorMidLine,
    /// 续写模型没下载、或这个构建没带 llama-server
    ModelMissing,
    /// 模型在加载（这次不等，后台继续加载）
    Loading,
    /// 被新的击键取消了
    Cancelled,
    /// 请求出错
    Error,
}

impl HideReason {
    pub const ALL: [HideReason; 15] = [
        Self::Empty,
        Self::Repeat,
        Self::Question,
        Self::Instruction,
        Self::Format,
        Self::Invented,
        Self::PartialMismatch,
        Self::LowConfidence,
        Self::Disabled,
        Self::EmptyContext,
        Self::CursorMidLine,
        Self::ModelMissing,
        Self::Loading,
        Self::Cancelled,
        Self::Error,
    ];

    pub fn code(self) -> &'static str {
        match self {
            Self::Empty => "empty",
            Self::Repeat => "repeat",
            Self::Question => "question",
            Self::Instruction => "instruction",
            Self::Format => "format",
            Self::Invented => "invented",
            Self::PartialMismatch => "partial_mismatch",
            Self::LowConfidence => "low_confidence",
            Self::Disabled => "disabled",
            Self::EmptyContext => "empty_context",
            Self::CursorMidLine => "cursor_mid_line",
            Self::ModelMissing => "model_missing",
            Self::Loading => "loading",
            Self::Cancelled => "cancelled",
            Self::Error => "error",
        }
    }
}

/// 「字」数：一个汉字算 1，一个英文词或数字串算 1，标点和空白不算。
pub fn units(s: &str) -> usize {
    let mut n = 0;
    let mut in_word = false;
    for c in s.chars() {
        if crate::text::is_cjk(c) {
            n += 1;
            in_word = false;
        } else if c.is_ascii_alphanumeric() || (in_word && matches!(c, '_' | '.' | '%')) {
            if !in_word {
                n += 1;
                in_word = true;
            }
        } else {
            in_word = false;
        }
    }
    n
}

/// 生成的一个片段（流式返回的一段文字）和它的对数概率（llama-server 的 `n_probs`）。
#[derive(Debug, Clone, PartialEq)]
pub struct Piece {
    pub text: String,
    pub logprob: Option<f32>,
}

/// 显示部分的把握：和 `raw[range]` 有重叠的片段的几何平均概率（0～1）。
/// 拿不到概率（服务端没给）时返回 `None`，调用方按「没把握」处理。
pub fn confidence(pieces: &[Piece], range: std::ops::Range<usize>) -> Option<f32> {
    let mut start = 0usize;
    let mut sum = 0f32;
    let mut n = 0usize;
    for p in pieces {
        let end = start + p.text.len();
        if end > range.start && start < range.end {
            sum += p.logprob?;
            n += 1;
        }
        start = end;
        if start >= range.end {
            break;
        }
    }
    (n > 0).then(|| (sum / n as f32).exp())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn units_count_chinese_chars_and_english_words() {
        assert_eq!(units("审阅，如有问题，请指正。"), 9);
        assert_eq!(units("下的文件上传到 server 上"), 9);
        assert_eq!(units("MER 6.9%"), 2);
        assert_eq!(units("，。 "), 0);
    }

    #[test]
    fn confidence_only_counts_the_shown_part() {
        let p = |t: &str, lp: f32| Piece {
            text: t.into(),
            logprob: Some(lp),
        };
        // 「审阅」「，」「如有」：显示前两个片段（6 + 3 字节）
        let pieces = [p("审阅", -0.1), p("，", -0.3), p("如有", -5.0)];
        let c = confidence(&pieces, 0..9).unwrap();
        assert!((c - (-0.2f32).exp()).abs() < 1e-6);
        // 范围从片段中间开始也算这个片段
        let c = confidence(&pieces, 3..6).unwrap();
        assert!((c - (-0.1f32).exp()).abs() < 1e-6);
        assert!(confidence(&pieces, 0..0).is_none());
        let none = [Piece {
            text: "x".into(),
            logprob: None,
        }];
        assert!(confidence(&none, 0..1).is_none());
    }

    #[test]
    fn reason_codes_are_unique() {
        let mut codes: Vec<_> = HideReason::ALL.iter().map(|r| r.code()).collect();
        codes.sort();
        codes.dedup();
        assert_eq!(codes.len(), HideReason::ALL.len());
        for r in HideReason::ALL {
            assert_eq!(serde_json::to_value(r).unwrap().as_str().unwrap(), r.code());
        }
    }
}
