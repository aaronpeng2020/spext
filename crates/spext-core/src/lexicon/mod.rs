//! 个人词库（M2 工作包 1，设计见 docs/m2.md）。
//!
//! - [`store`]：SQLite 里的词条、改正对、各设备的计数（表结构按以后多端同步的要求：UUIDv7 主键、
//!   更新时间、删除标记、计数按设备分别记）。
//! - [`index`]：内存里的索引：同音 / 近音候选、规则层的直接替换、热词挑选、一句话里用到了哪些词。
//! - [`harvest`]：从历史输入里统计反复出现的词和短语，整理进词库。
//! - [`io`]：导入导出（文本或 JSON）。
//! - [`pinyin`]、[`dict`]：读音和通用词典（jieba 词典裁过的部分）。

pub mod dict;
pub mod harvest;
pub mod index;
pub mod io;
pub mod pinyin;
pub mod store;

pub use index::{Candidate, LexiconIndex, Relation, Replacement};
pub use store::Store;

use serde::{Deserialize, Serialize};

/// 词条从哪来。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    /// 用户手动添加（Handy 的自定义词也算这一类，但不存进数据库）
    Manual,
    /// 从历史输入里统计出来的
    History,
    /// 添加改正对时，对词自动进词库
    Correction,
    /// 导入的
    Import,
}

impl Source {
    pub fn code(self) -> &'static str {
        match self {
            Self::Manual => "manual",
            Self::History => "history",
            Self::Correction => "correction",
            Self::Import => "import",
        }
    }

    pub fn from_code(s: &str) -> Self {
        match s {
            "history" => Self::History,
            "correction" => Self::Correction,
            "import" => Self::Import,
            _ => Self::Manual,
        }
    }

    /// 默认权重：用户明确要的（手动添加）2，其余 1。
    pub fn default_weight(self) -> f64 {
        match self {
            Self::Manual => 2.0,
            _ => 1.0,
        }
    }
}

/// 改正对从哪来。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PairSource {
    Manual,
    Import,
    /// 从用户的修改中学到的（下一个工作包）
    Learned,
}

impl PairSource {
    pub fn code(self) -> &'static str {
        match self {
            Self::Manual => "manual",
            Self::Import => "import",
            Self::Learned => "learned",
        }
    }

    pub fn from_code(s: &str) -> Self {
        match s {
            "import" => Self::Import,
            "learned" => Self::Learned,
            _ => Self::Manual,
        }
    }
}

/// 建索引用的一个词条。
#[derive(Debug, Clone, PartialEq)]
pub struct TermInfo {
    /// 数据库里的 id；Handy 的自定义词为空串
    pub id: String,
    pub term: String,
    pub source: Source,
    pub weight: f64,
    /// 各设备使用次数之和
    pub uses: u64,
    pub last_used_at: Option<i64>,
    pub created_at: i64,
}

/// 建索引用的一个改正对。
#[derive(Debug, Clone, PartialEq)]
pub struct PairInfo {
    pub id: String,
    pub wrong: String,
    pub right: String,
    /// 各设备改正次数之和
    pub count: u64,
    pub confirmed: bool,
    pub source: PairSource,
}

/// 建索引的材料。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Snapshot {
    pub terms: Vec<TermInfo>,
    pub pairs: Vec<PairInfo>,
    /// 说话人历史里出现过的、不算很常用的词（从历史统计的中间结果来，不一定进了词库）。
    /// 判断一句话是不是在说说话人常说的话题，见 [`LexiconIndex::candidates`]。
    pub topic: Vec<String>,
}

impl Snapshot {
    /// 并入 Handy 的「自定义词」：当作手动添加的词，不存数据库（见 docs/m2.md「和 Handy 自定义词的关系」）。
    pub fn with_custom_words(mut self, words: &[String]) -> Self {
        for w in words {
            let w = w.trim();
            if w.is_empty() {
                continue;
            }
            self.terms.push(TermInfo {
                id: String::new(),
                term: w.to_string(),
                source: Source::Manual,
                weight: Source::Manual.default_weight(),
                uses: 0,
                last_used_at: None,
                created_at: 0,
            });
        }
        self
    }
}

/// 评测和测试用：内存里建一份词库（导入 `lexicon`——导出格式的 JSON——再统计 `history` 里的句子、整理），
/// 返回它的索引。和应用走同一套导入、统计、整理的代码。
pub fn index_from_fixture(lexicon: Option<&str>, history: &[String]) -> LexiconIndex {
    let Ok(store) = Store::open_in_memory() else {
        return LexiconIndex::default();
    };
    if let Some(json) = lexicon {
        let _ = io::import(&store, json);
    }
    if !history.is_empty() {
        let idx = LexiconIndex::build(&store.snapshot().unwrap_or_default());
        let _ = harvest::ingest(&store, &idx, history, now_ms());
        let _ = harvest::promote(&store);
    }
    LexiconIndex::build(&store.snapshot().unwrap_or_default())
}

/// 查重和比较用的写法：全角字母数字换成半角、英文小写、去掉空白。
/// 「GPU 服务器」「gpu服务器」「ＧＰＵ服务器」是同一个词。
pub fn match_key(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_whitespace())
        .map(|c| match c {
            '\u{FF01}'..='\u{FF5E}' => char::from_u32(c as u32 - 0xFEE0).unwrap_or(c),
            _ => c,
        })
        .flat_map(char::to_lowercase)
        .collect()
}

/// 整理显示用的写法：去掉首尾空白，中间的空白合成一个。
pub fn clean_term(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// 现在的毫秒时间戳。
pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn match_key_ignores_case_width_and_spaces() {
        assert_eq!(match_key("GPU 服务器"), match_key("gpu服务器"));
        assert_eq!(match_key("ＧＰＵ服务器"), "gpu服务器");
        assert_eq!(clean_term("  Visual   Studio Code "), "Visual Studio Code");
    }
}
