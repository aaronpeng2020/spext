//! 联想（iOS 上只在候选栏用，续写请求由 Swift 发到线上端点）：取窗口、组装提示词、清理和截断、
//! 置信度、按词切分、个人化检索。和桌面端同一份逻辑（`src-tauri/src/spext/autocomplete.rs`）。
//!
//! 纯函数任何线程都能调。[`Retriever`] 是一个对象：调用方显式建、显式丢，键盘不需要联想时不建，
//! 免得把历史索引常驻在键盘进程里。

use crate::history::HistoryStore;
use crate::lexicon::Lexicon;
use spext_core::autocomplete::{self as core, clean, prompt, retrieve, window, words};
use std::sync::{Arc, RwLock};

/// 不确定的灰字不显示：置信度低于它就隐藏（和桌面端的默认值一样）。
#[uniffi::export]
pub fn autocomplete_default_threshold() -> f32 {
    core::DEFAULT_THRESHOLD
}

/// 一次续写用的窗口。
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AutocompleteWindow {
    /// 窗口里交给模型的前文（不含 `partial`）
    pub prompt: String,
    /// 结尾的空白和没打完的英文单词（例如 `" Cur"`）；续写必须以它开头，显示时去掉它
    pub partial: String,
    /// 窗口在 `before` 里的起点（UTF-8 字节）
    pub start: u64,
    /// 窗口里的前文（含 `partial`），清理时作为 `before` 传给 [`clean_suggestion`]
    pub before: String,
}

/// 截窗口：最多 `max_chars` 个字符，起点按 `step` 个字符成块移动并对齐到句子边界（缓存友好）。
/// 桌面端：GPU 400 字、CPU 200 字，步长取上限的四分之一。
#[uniffi::export]
pub fn autocomplete_window(before: String, max_chars: u64, step: u64) -> AutocompleteWindow {
    let w = window::split(&before, max_chars as usize, step as usize);
    AutocompleteWindow {
        prompt: w.prompt.to_string(),
        partial: w.partial.to_string(),
        start: w.start as u64,
        before: before[w.start..].to_string(),
    }
}

/// 个人化检索的结果。
#[derive(Debug, Clone, Default, PartialEq, Eq, uniffi::Record)]
pub struct PersonalContext {
    pub history: Vec<String>,
    pub terms: Vec<String>,
}

/// 组装好的续写提示词。
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AutocompletePrompt {
    /// 交给基座模型的完整提示词（个人化提示 + 窗口前文），不套聊天模板
    pub prompt: String,
    /// 放进提示词的个人化内容，清理时作为 `known` 传给 [`clean_suggestion`]（判断数字是不是编的）
    pub known: String,
    /// llama-server 的 GBNF 语法（只允许以没打完的单词开头）；线上端点不支持时忽略
    pub grammar: Option<String>,
}

#[uniffi::export]
pub fn autocomplete_prompt(
    window: AutocompleteWindow,
    personal: PersonalContext,
) -> AutocompletePrompt {
    let p = retrieve::Personal {
        history: personal.history,
        terms: personal.terms,
    };
    let header = prompt::header(&p);
    AutocompletePrompt {
        prompt: prompt::build(&header, &window.prompt),
        grammar: prompt::partial_grammar(&window.partial),
        known: header,
    }
}

/// 清理的结果：能显示时 `text` 有值，`range_*` 是它对应续写原文的字节范围（算置信度用）；
/// 不显示时 `hide_reason` 是原因代码（`repeat`、`question`、`invented`……）。
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CleanedSuggestion {
    pub text: Option<String>,
    pub range_start: u64,
    pub range_end: u64,
    pub hide_reason: Option<String>,
}

/// 清理和截断模型的续写。`before`、`partial` 来自 [`autocomplete_window`]，`known` 来自 [`autocomplete_prompt`]；
/// `complete`：生成是自然停下的（不是到了长度上限）。
#[uniffi::export]
pub fn clean_suggestion(
    before: String,
    raw: String,
    partial: String,
    known: String,
    complete: bool,
) -> CleanedSuggestion {
    match clean::clean(&clean::Input {
        before: &before,
        raw: &raw,
        partial: &partial,
        known: &known,
        complete,
    }) {
        Ok(c) => CleanedSuggestion {
            text: Some(c.text),
            range_start: c.range.start as u64,
            range_end: c.range.end as u64,
            hide_reason: None,
        },
        Err(r) => CleanedSuggestion {
            text: None,
            range_start: 0,
            range_end: 0,
            hide_reason: Some(r.code().to_string()),
        },
    }
}

/// 流式返回的一段文字和它的对数概率（端点给了 `logprobs` 时）。
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct TokenPiece {
    pub text: String,
    pub logprob: Option<f32>,
}

/// 显示部分的把握（0～1）：和 `raw[start..end]` 有重叠的片段的几何平均概率。拿不到概率时为空（按「没把握」处理）。
#[uniffi::export]
pub fn suggestion_confidence(
    pieces: Vec<TokenPiece>,
    range_start: u64,
    range_end: u64,
) -> Option<f32> {
    let pieces: Vec<core::Piece> = pieces
        .into_iter()
        .map(|p| core::Piece {
            text: p.text,
            logprob: p.logprob,
        })
        .collect();
    core::confidence(&pieces, range_start as usize..range_end as usize)
}

/// 「一次接受一个词」的切分：首尾相接正好是 `text`。中文用 jieba（第一次调用会载入词典），
/// `terms`（个人词库的词）整个算一个。
#[uniffi::export]
pub fn split_suggestion_words(text: String, terms: Vec<String>) -> Vec<String> {
    words::split_words(&text, &terms)
}

/// 个人化检索：在说话人自己的历史里找和光标前文相关的句子和词（BM25）。
///
/// 建：`Retriever()` 后 `setTerms` + `addEntry`，或者 `Retriever.fromStores` 从历史库和词库读。
/// 内存随历史条数增长（5 万条历史约几十 MB，桌面端实测见 docs/m3.md），键盘里用前想好条数上限。
#[derive(uniffi::Object)]
pub struct Retriever {
    inner: RwLock<retrieve::Retriever>,
}

impl Default for Retriever {
    fn default() -> Self {
        Self {
            inner: RwLock::new(retrieve::Retriever::new()),
        }
    }
}

#[uniffi::export]
impl Retriever {
    #[uniffi::constructor]
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    /// 从历史库读最近 `limit` 条（用户最终拿到的文本：改后 > 校正后 > 识别原文），词库的词先设上。
    #[uniffi::constructor]
    pub fn from_stores(
        history: Arc<HistoryStore>,
        lexicon: Option<Arc<Lexicon>>,
        limit: u32,
    ) -> Result<Arc<Self>, crate::history::HistoryError> {
        let r = Self::default();
        if let Some(lex) = lexicon {
            if let Ok(terms) = lex.term_texts() {
                r.set_terms(terms);
            }
        }
        for text in history.recent_final_texts(limit)? {
            r.add_entry(text);
        }
        Ok(Arc::new(r))
    }

    /// 先设词库：句子里的词库词整个算一个特征。
    pub fn set_terms(&self, terms: Vec<String>) {
        if let Ok(mut r) = self.inner.write() {
            r.set_terms(terms);
        }
    }

    pub fn add_entry(&self, text: String) {
        if let Ok(mut r) = self.inner.write() {
            r.add_entry(&text);
        }
    }

    /// 收了几句话。
    pub fn len(&self) -> u64 {
        self.inner.read().map(|r| r.len() as u64).unwrap_or(0)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// 和光标前文相关的历史句子和词。`partial` 是没打完的单词（[`AutocompleteWindow::partial`] 去掉空白）。
    pub fn query(&self, before: String, partial: String) -> PersonalContext {
        self.inner
            .read()
            .map(|r| {
                let p = r.query(&before, &partial);
                PersonalContext {
                    history: p.history,
                    terms: p.terms,
                }
            })
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_prompt_clean_and_words() {
        let before = "周会改到周四上午十点，我们在飞书上开。下周的 Spe".to_string();
        let w = autocomplete_window(before.clone(), 200, 50);
        assert_eq!(w.partial, " Spe");
        let r = Retriever::new();
        r.set_terms(vec!["SPEXT".into(), "飞书".into()]);
        r.add_entry("我们用飞书开周会，SPEXT 的进度在周会上讲".into());
        r.add_entry("今天天气不错".into());
        let personal = r.query(w.before.clone(), w.partial.trim().into());
        let p = autocomplete_prompt(w.clone(), personal);
        assert!(p.prompt.ends_with(&w.prompt));
        assert!(p.grammar.is_some());
        let c = clean_suggestion(
            w.before.clone(),
            " 发布会也在飞书上开".into(),
            w.partial.clone(),
            p.known.clone(),
            true,
        );
        // 续写必须以没打完的单词开头
        assert_eq!(c.hide_reason.as_deref(), Some("partial_mismatch"));
        let c = clean_suggestion(
            w.before.clone(),
            " Spext 发布会也在飞书上开".into(),
            w.partial.clone(),
            p.known,
            true,
        );
        let text = c.text.expect("shown");
        assert!(!text.is_empty());
        let words = split_suggestion_words("发布会也在飞书上开".into(), vec!["飞书".into()]);
        assert_eq!(words.concat(), "发布会也在飞书上开");
        assert!(words.contains(&"飞书".to_string()));
        let conf = suggestion_confidence(
            vec![TokenPiece {
                text: " Spext".into(),
                logprob: Some(-0.1),
            }],
            0,
            3,
        );
        assert!(conf.unwrap() > 0.8);
    }
}
