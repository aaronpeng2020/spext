//! 从历史输入里统计反复出现的词和短语，整理进词库（来源「从历史统计」）。
//!
//! 分两步，见 docs/m2.md「从历史自动建词库」：
//!
//! 1. [`ingest`]：每条新的输入（只看文字，不存原句）抽出候选词，累加到 `history_terms`；
//!    词库里已有的词在这句里出现了就给使用次数 +1。
//! 2. [`promote`]：把出现得够多、有区分度的候选词加进词库。
//!
//! 抽词：
//! - 中文用 jieba 分词带词性，留名词、动词、名动词、简称、词典外的新词（2 字以上）；
//! - 英文：2 个字母以上的词（`GitHub`、`CI`、`GPT-4`、`Node.js`，也包括普通英文词）；
//! - 相邻两个都留下的词再拼成一个短语（「向量」+「数据库」、「GPU」+「服务器」），整理时只收
//!   两部分经常一起出现的。

use super::dict::{self, COMMON_FREQ};
use super::index::LexiconIndex;
use super::store::{Result, Store};
use super::{match_key, Source};
use std::collections::HashMap;

/// 进词库的门槛：出现次数和出现在几条输入里。
pub const MIN_COUNT: u64 = 3;
pub const MIN_DOCS: u64 = 2;
/// 「从历史统计」的词最多几个。
pub const MAX_HISTORY_TERMS: usize = 2000;
/// 中间表最多留几个候选。
pub const MAX_CANDIDATES: usize = 20_000;
/// 短语的两部分要经常一起出现：短语次数 ≥ 两部分中较少那个的这个比例。
pub const PHRASE_COHESION: f64 = 0.5;
/// 有区分度：在用户输入里的相对频率是通用语料里的多少倍以上。
pub const MIN_SPECIFICITY: f64 = 20.0;
/// 算相对频率时，用户输入的总词数至少按这么多算：历史很少时（几句话），
/// 任何出现 3 次的词相对频率都很高，「时候」也会显得有区分度。
pub const MIN_TOTAL_TOKENS: u64 = 2000;

/// 很常见的英文虚词和口头语：中英混说里常夹着它们（「ok」「so」「like」），不是用户的专有词。
const ENGLISH_STOPWORDS: &[&str] = &[
    "a", "about", "after", "again", "all", "also", "am", "an", "and", "any", "are", "as", "at",
    "be", "because", "been", "before", "but", "by", "can", "could", "did", "do", "does", "don't",
    "for", "from", "get", "go", "going", "got", "had", "has", "have", "he", "her", "here", "him",
    "his", "how", "i", "i'm", "if", "in", "into", "is", "it", "it's", "its", "just", "know",
    "like", "lol", "make", "me", "more", "my", "no", "not", "now", "of", "oh", "ok", "okay", "on",
    "one", "or", "other", "our", "out", "really", "right", "say", "see", "she", "so", "some",
    "than", "that", "that's", "the", "their", "them", "then", "there", "these", "they", "thing",
    "think", "this", "those", "to", "too", "uh", "um", "up", "us", "very", "was", "we", "well",
    "were", "what", "when", "where", "which", "who", "why", "will", "with", "would", "yeah", "yes",
    "you", "your",
];

fn keep_tag(tag: &str) -> bool {
    tag.starts_with('n') && tag != "nr" && tag != "nrfg" && tag != "ng"
        || matches!(tag, "v" | "vn" | "x" | "j" | "eng" | "an")
}

/// 分词器猜出来的新词（不在词典里），开头或结尾是代词、副词、助词这类虚字的（「我来」「我刚」），
/// 多半是两个词粘在一起，不要。
fn function_edge(word: &str, tag: &str) -> bool {
    if tag != "x" {
        return false;
    }
    let d = dict::get();
    let is_function = |c: Option<char>| {
        c.and_then(|c| d.tag(&c.to_string())).is_some_and(|t| {
            matches!(
                t.chars().next(),
                Some('r' | 'd' | 'u' | 'y' | 'p' | 'c' | 'e' | 'o')
            )
        })
    };
    is_function(word.chars().next()) || is_function(word.chars().last())
}

/// 一个词能不能当候选。
fn candidate_token(word: &str, tag: &str) -> bool {
    let han = word.chars().filter(|c| crate::text::is_cjk(*c)).count();
    let letters = word.chars().filter(|c| c.is_ascii_alphabetic()).count();
    if han > 0 {
        han == word.chars().count() && han >= 2 && keep_tag(tag) && !function_edge(word, tag)
    } else {
        letters >= 2
            && word.chars().all(|c| c.is_ascii_graphic())
            && !ENGLISH_STOPWORDS.contains(&word.to_ascii_lowercase().as_str())
    }
}

/// 一句话里的候选（去重）：`(归一后的写法, 显示的写法, 出现次数)`。
pub fn extract(text: &str) -> Vec<(String, String, u64)> {
    let d = dict::get();
    let tags = d.jieba().tag(text, true);
    let mut out: HashMap<String, (String, u64)> = HashMap::new();
    let mut add = |term: String| {
        let key = match_key(&term);
        out.entry(key).or_insert((term, 0)).1 += 1;
    };
    // 上一个留下的词，和它后面是不是紧挨着（中间至多一个空格）
    let mut prev: Option<&str> = None;
    let mut gap_ok = true;
    for t in &tags {
        let w = t.word;
        if w.trim().is_empty() {
            if w == " " && prev.is_some() {
                continue; // 中英文之间的一个空格不打断短语
            }
            prev = None;
            continue;
        }
        if candidate_token(w, t.tag) {
            add(w.to_string());
            if let (Some(p), true) = (prev, gap_ok) {
                let latin = |s: &str| s.chars().any(|c| c.is_ascii_alphabetic());
                let phrase = if latin(p) || latin(w) {
                    format!("{p} {w}")
                } else {
                    format!("{p}{w}")
                };
                if phrase.chars().count() <= 12 {
                    add(phrase);
                }
            }
            prev = Some(w);
            gap_ok = true;
        } else {
            prev = None;
        }
    }
    out.into_iter().map(|(k, (t, n))| (k, t, n)).collect()
}

/// 统计一批新的输入：累加候选，给词库里出现的词加使用次数。`index` 是当前词库的索引。
pub fn ingest(store: &Store, index: &LexiconIndex, texts: &[String], at: i64) -> Result<()> {
    let mut total: HashMap<String, (String, u64, u64)> = HashMap::new();
    for text in texts {
        let text = text.trim();
        if text.is_empty() {
            continue;
        }
        for (key, term, n) in extract(text) {
            let e = total.entry(key).or_insert((term, 0, 0));
            e.1 += n;
            e.2 += 1;
        }
        let present = index.present_terms(text);
        if !present.is_empty() {
            store.bump_usage(&present, at)?;
        }
    }
    let items: Vec<(String, String, u64, u64)> = total
        .into_iter()
        .map(|(k, (t, c, d))| (k, t, c, d))
        .collect();
    store.merge_history_terms(&items, at)?;
    store.prune_history_terms(MAX_CANDIDATES)
}

/// 一个候选为什么没进词库（测试和调试用）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Skip {
    TooRare,
    Common,
    LoosePhrase,
    LikelyAsrError,
    Deleted,
}

/// 判断一个统计结果能不能进词库，能的话给出排序分。
fn judge(
    t: &super::store::HistoryTerm,
    by_key: &HashMap<&str, &super::store::HistoryTerm>,
    total_count: u64,
) -> std::result::Result<f64, Skip> {
    if t.count < MIN_COUNT || t.docs < MIN_DOCS {
        return Err(Skip::TooRare);
    }
    let d = dict::get();
    let plain: String = t.term.split_whitespace().collect();
    let han_only = plain.chars().all(crate::text::is_cjk);
    let freq = if han_only { d.freq(&plain) } else { 0 };
    // 区分度：用户输入里的相对频率 / 通用语料里的相对频率
    let user_rate = t.count as f64 / total_count.max(MIN_TOTAL_TOKENS) as f64;
    let corpus_rate = (f64::from(freq) + 1.0) / d.total() as f64;
    let specificity = user_rate / corpus_rate;
    if han_only && freq > 0 && specificity < MIN_SPECIFICITY {
        return Err(Skip::Common);
    }
    // 短语：两部分要经常一起出现
    let parts: Vec<&str> = if t.term.contains(' ') {
        t.term.splitn(2, ' ').collect()
    } else if han_only && freq == 0 {
        let toks: Vec<&str> = d
            .jieba()
            .cut(&plain, false)
            .into_iter()
            .map(|x| x.word)
            .collect();
        if toks.len() == 2 && toks.iter().all(|w| w.chars().count() >= 2) {
            toks
        } else {
            Vec::new()
        }
    } else {
        Vec::new()
    };
    if parts.len() == 2 {
        let part_count = |p: &str| by_key.get(match_key(p).as_str()).map(|x| x.count);
        if let (Some(a), Some(b)) = (part_count(parts[0]), part_count(parts[1])) {
            if (t.count as f64) < PHRASE_COHESION * a.min(b) as f64 {
                return Err(Skip::LoosePhrase);
            }
        }
    }
    // 识别错误：词典外（或很少见）的词和一个很常用的词读音完全相同，而且它也不是别的词的一部分
    // （「电闹」← 电脑，不收；「会话」和「绘画」同音，但词典里有「会话式」，收）
    if han_only
        && freq < COMMON_FREQ
        && d.common_homophone(&plain).is_some()
        && !d.inside_longer_word(&plain)
    {
        return Err(Skip::LikelyAsrError);
    }
    let shape = if !han_only {
        let special = plain.chars().skip(1).any(|c| c.is_ascii_uppercase())
            || plain
                .chars()
                .any(|c| c.is_ascii_digit() || ".-+#".contains(c));
        if special {
            3.0
        } else {
            1.5
        }
    } else if freq == 0 {
        2.0
    } else {
        1.0
    };
    Ok(t.docs as f64 * shape * specificity.max(1.0).ln().max(1.0))
}

/// 把够格的统计结果加进词库，返回新加了几个。用户删过的不再加。
pub fn promote(store: &Store) -> Result<usize> {
    let terms = store.history_terms()?;
    let total_count: u64 = terms
        .iter()
        .filter(|t| !t.term.contains(' ') && !t.key.is_empty())
        .map(|t| t.count)
        .sum();
    let by_key: HashMap<&str, &super::store::HistoryTerm> =
        terms.iter().map(|t| (t.key.as_str(), t)).collect();
    let mut ok: Vec<(f64, &super::store::HistoryTerm)> = terms
        .iter()
        .filter_map(|t| judge(t, &by_key, total_count).ok().map(|s| (s, t)))
        .collect();
    ok.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    let have = store.count_by_source(Source::History)?;
    let mut added = 0;
    for (_, t) in ok {
        if have + added >= MAX_HISTORY_TERMS {
            break;
        }
        if store.is_tombstoned(&t.key)? {
            continue;
        }
        let before = store.has_term(&t.key)?;
        if let Some(id) = store.add_term(&t.term, Source::History)? {
            if !before {
                // 进词库之前在历史里已经出现过这么多条，算作使用次数
                store.set_usage_at_least(&id, t.docs)?;
                added += 1;
            }
        }
    }
    Ok(added)
}

/// 调试用：说明每个候选为什么进或没进。
pub fn explain(store: &Store) -> Result<Vec<(String, std::result::Result<f64, Skip>)>> {
    let terms = store.history_terms()?;
    let total_count: u64 = terms
        .iter()
        .filter(|t| !t.term.contains(' '))
        .map(|t| t.count)
        .sum();
    let by_key: HashMap<&str, &super::store::HistoryTerm> =
        terms.iter().map(|t| (t.key.as_str(), t)).collect();
    Ok(terms
        .iter()
        .map(|t| (t.term.clone(), judge(t, &by_key, total_count)))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexicon::Snapshot;

    fn texts(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn extracts_terms_and_phrases() {
        let got: Vec<String> = extract("那台 GPU 服务器上的向量数据库要用 pgvector 重建")
            .into_iter()
            .map(|x| x.1)
            .collect();
        for want in [
            "GPU",
            "服务器",
            "GPU 服务器",
            "pgvector",
            "向量",
            "数据库",
            "向量数据库",
        ] {
            assert!(got.iter().any(|g| g == want), "{want} not in {got:?}");
        }
        assert!(!got.iter().any(|g| g == "的" || g == "要"));
    }

    #[test]
    fn builds_a_lexicon_from_repeated_terms() {
        let s = Store::open_in_memory().unwrap();
        let idx = LexiconIndex::build(&Snapshot::default());
        let history = texts(&[
            "把向量数据库迁到 pgvector 上",
            "pgvector 的索引建好了吗",
            "向量数据库那边先别动",
            "我们今天把向量数据库的 pgvector 升级一下",
            "我觉得这个时候可以",
            "这个时候先别发",
            "什么时候发版",
        ]);
        ingest(&s, &idx, &history, 1).unwrap();
        let added = promote(&s).unwrap();
        let terms: Vec<String> = s
            .list_terms()
            .unwrap()
            .into_iter()
            .map(|t| t.term)
            .collect();
        assert!(terms.contains(&"pgvector".to_string()), "{terms:?}");
        assert!(terms.contains(&"向量数据库".to_string()), "{terms:?}");
        assert!(!terms.contains(&"时候".to_string()), "{terms:?}");
        assert_eq!(added, terms.len());
        // 再整理一次不会重复加
        assert_eq!(promote(&s).unwrap(), 0);
    }

    #[test]
    fn repeated_asr_errors_are_not_learned() {
        let s = Store::open_in_memory().unwrap();
        let idx = LexiconIndex::build(&Snapshot::default());
        // 「电脑」一直被识别成「电闹」，用户没改：不能把「电闹」学进词库
        let history = texts(&["记得带电闹", "电闹没电了", "新电闹到了", "电闹又卡了"]);
        ingest(&s, &idx, &history, 1).unwrap();
        promote(&s).unwrap();
        let terms: Vec<String> = s
            .list_terms()
            .unwrap()
            .into_iter()
            .map(|t| t.term)
            .collect();
        assert!(!terms.contains(&"电闹".to_string()), "{terms:?}");
    }

    #[test]
    fn usage_counts_follow_the_history() {
        let s = Store::open_in_memory().unwrap();
        s.add_term("会话", Source::Manual).unwrap();
        let idx = LexiconIndex::build(&s.snapshot().unwrap());
        ingest(
            &s,
            &idx,
            &texts(&["开个新会话", "这个会话太长了", "你好"]),
            5,
        )
        .unwrap();
        let t = &s.list_terms().unwrap()[0];
        assert_eq!(t.uses, 2);
        assert_eq!(t.last_used_at, Some(5));
    }

    #[test]
    fn deleted_terms_are_not_promoted_again() {
        let s = Store::open_in_memory().unwrap();
        let idx = LexiconIndex::build(&Snapshot::default());
        let history = texts(&["pgvector 好用", "pgvector 很快", "又是 pgvector"]);
        ingest(&s, &idx, &history, 1).unwrap();
        promote(&s).unwrap();
        let id = s.list_terms().unwrap()[0].id.clone();
        s.delete_term(&id).unwrap();
        ingest(&s, &idx, &history, 2).unwrap();
        promote(&s).unwrap();
        assert!(s.list_terms().unwrap().is_empty());
    }
}
