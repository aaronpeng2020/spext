//! 个人化检索：只把和当前前文相关的几句历史、几个词库里的词放进提示词。
//!
//! 阶段 0 实测：把全部历史塞进提示词会串台（不相关的聊天里冒出项目名），只放字面相关的串台降为 0
//! （docs/phase0/autocomplete-prototype.md 1.5）。这里是它的正式版：
//!
//! - 语料：历史输入按句子切开（每条用用户最终拿到的文本：改后 > 校正后 > 识别原文），去重；
//! - 特征：中文按 jieba 分词，两个字以上的词整个算一个，连着的单字之间取二元组；英文词（小写）；
//! - 倒排索引 + BM25（词频都按 1 算），太常见的特征（语料够多时出现在一成以上的句子里）不参与；
//! - 查询：前文的最后 [`QUERY_CHARS`] 个字。得分过 [`MIN_SCORE`]、命中的特征占查询的 [`MIN_COVERAGE`] 以上、
//!   且不低于最高分的 [`RELATIVE`] 的，
//!   最多取 [`TOP_K`] 句，按加入顺序排（同一组结果拼出来的提示词一样，前缀缓存才稳）；
//! - 词库：只放「出现在取到的句子里」的词，和「补全前文结尾半个英文单词」的词。
//!
//! 全在内存里，5 万条历史时一次查询的耗时见 docs/m3.md（`examples/autocomplete_bench.rs`）。

use crate::lexicon::match_key;
use crate::text::is_cjk;
use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};

/// 查询用前文的最后多少个字。
pub const QUERY_CHARS: usize = 30;
/// 最多放几句历史。
pub const TOP_K: usize = 3;
/// 最多放几个词库里的词。
pub const MAX_TERMS: usize = 6;
/// 一句历史最多放多少个字（太长的截断）。
pub const MAX_SENTENCE_CHARS: usize = 60;
/// 得分门槛（BM25 再乘通用词频的权重，见 [`general_weight`]）。一个只在少数句子里出现、
/// 又不是常用词的二元组约 1.5～8 分。
pub const MIN_SCORE: f32 = 0.8;
/// 相对门槛：不到最高分的这个比例就不要（只沾了一点边的句子比没有更糟）。
pub const RELATIVE: f32 = 0.5;
/// 覆盖率门槛：命中的特征（按 IDF × 通用词频权重）至少占查询全部特征的这个比例
/// （历史里没出现过的特征按最大的 IDF 算）。挡住「只碰巧共用一个词」的句子（docs/m3.md「实现时的调整」）。
pub const MIN_COVERAGE: f32 = 0.15;

const K1: f32 = 1.2;
const B: f32 = 0.75;

/// 检索结果。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Personal {
    pub history: Vec<String>,
    pub terms: Vec<String>,
}

impl Personal {
    pub fn is_empty(&self) -> bool {
        self.history.is_empty() && self.terms.is_empty()
    }
}

#[derive(Default)]
pub struct Retriever {
    docs: Vec<String>,
    doc_len: Vec<u16>,
    total_len: u64,
    seen: HashMap<String, u32>,
    postings: HashMap<u64, Vec<u32>>,
    terms: Vec<String>,
    /// 含汉字的词库词（小写），按首字分组：句子里出现就整个算一个特征，不受分词影响
    /// （jieba 会把「飞书上开周会」切成「飞 / 书上 / 开」）。
    cjk_terms: HashMap<char, Vec<String>>,
}

/// 特征和它在通用语言里的权重（见 [`general_weight`]）。
///
/// - 中文：一段连续的汉字先用 jieba 分词（不用 HMM），两个字以上的词整个是一个特征（取哈希、置第 62 位）；
///   连在一起的单字之间取二元组（直接编码两个字符的码位），词典外的词（「周会」被切成「周」「会」）也能对上。
///   不取跨词边界的二元组：「增加一个」里的「加一」、「工作总结」里的「作总」会和不相关的句子碰巧对上
///   （docs/m3.md「实现时的调整」）。
/// - 英文：两个字母以上的词（小写）取哈希、置最高位。
fn features(text: &str) -> Vec<(u64, f32)> {
    let lower = text.to_lowercase();
    let mut out: Vec<(u64, f32)> = Vec::new();
    let mut run = String::new();
    let mut word = String::new();
    let flush_word = |word: &mut String, out: &mut Vec<(u64, f32)>| {
        if word.chars().count() >= 2 {
            out.push((hash(word) | (1 << 63), 1.0));
        }
        word.clear();
    };
    let flush_run = |run: &mut String, out: &mut Vec<(u64, f32)>| {
        if !run.is_empty() {
            cjk_features(run, out);
        }
        run.clear();
    };
    for c in lower.chars() {
        if is_cjk(c) {
            flush_word(&mut word, &mut out);
            run.push(c);
        } else {
            flush_run(&mut run, &mut out);
            if c.is_ascii_alphanumeric() || (!word.is_empty() && matches!(c, '-' | '.' | '_')) {
                word.push(c);
            } else {
                flush_word(&mut word, &mut out);
            }
        }
    }
    flush_word(&mut word, &mut out);
    flush_run(&mut run, &mut out);
    out.sort_unstable_by_key(|f| f.0);
    out.dedup_by_key(|f| f.0);
    out
}

/// 中文词的特征：哈希、清最高位、置第 62 位（和二元组、英文词分开）。
fn word_feature(w: &str) -> u64 {
    (hash(w) & !(1 << 63)) | (1 << 62)
}

fn hash(s: &str) -> u64 {
    let mut h = DefaultHasher::new();
    s.hash(&mut h);
    h.finish()
}

fn cjk_features(run: &str, out: &mut Vec<(u64, f32)>) {
    let dict = crate::lexicon::dict::get();
    let mut prev_single: Option<char> = None;
    for tok in dict.jieba().cut(run, false) {
        let w = tok.word;
        let mut cs = w.chars();
        match (cs.next(), cs.next()) {
            (Some(c), None) => {
                if let Some(p) = prev_single {
                    let bigram: String = [p, c].iter().collect();
                    out.push((
                        ((p as u64) << 32) | c as u64,
                        general_weight(dict.freq(&bigram)),
                    ));
                }
                prev_single = Some(c);
            }
            (Some(_), Some(_)) => {
                out.push((
                    (hash(w) & !(1 << 63)) | (1 << 62),
                    general_weight(dict.freq(w)),
                ));
                prev_single = None;
            }
            _ => {}
        }
    }
}

/// 按句子切开一条历史。
pub fn sentences(text: &str) -> Vec<String> {
    text.split(['。', '！', '？', '!', '?', '\n', '；', ';'])
        .map(str::trim)
        .filter(|s| crate::text::content_len(s) >= 4)
        .map(|s| s.chars().take(MAX_SENTENCE_CHARS).collect())
        .collect()
}

/// 通用语言里越常用的词权重越低：历史少的时候 IDF 分不出「还是」「今晚」这种常用词和「周会」「飞书」这种
/// 专门的词，用 jieba 词典的词频补上。词典外的词（「周会」）是 1，「今晚」（1509）约 0.36，
/// 「还是」（9922）0.2，「我们」0.15。英文词不调整。
fn general_weight(freq: u32) -> f32 {
    (1.0 - (1.0 + freq as f32).log10() / 5.0).clamp(0.15, 1.0)
}

impl Retriever {
    pub fn new() -> Self {
        Self::default()
    }

    /// 历史里的句子数。
    pub fn len(&self) -> usize {
        self.docs.len()
    }

    pub fn is_empty(&self) -> bool {
        self.docs.is_empty()
    }

    /// 加一条历史（切成句子，重复的句子只留一份）。
    pub fn add_entry(&mut self, text: &str) {
        for s in sentences(text) {
            let key = match_key(&s);
            if self.seen.contains_key(&key) {
                continue;
            }
            let feats = self.features(&s);
            if feats.is_empty() {
                continue;
            }
            let id = self.docs.len() as u32;
            self.seen.insert(key, id);
            for (f, _) in &feats {
                self.postings.entry(*f).or_default().push(id);
            }
            self.doc_len.push(feats.len().min(u16::MAX as usize) as u16);
            self.total_len += feats.len() as u64;
            self.docs.push(s);
        }
    }

    /// 词库里的词（个人词库 + Handy 的自定义词）。
    ///
    /// 先设词库再加历史：词库里的词在句子里出现会整个算一个特征，之后才加进词库的词对已经加过的句子不起作用。
    pub fn set_terms(&mut self, terms: Vec<String>) {
        self.cjk_terms.clear();
        for t in &terms {
            let t = t.trim().to_lowercase();
            if t.chars().count() >= 2 && t.chars().any(is_cjk) {
                if let Some(c) = t.chars().next() {
                    let list = self.cjk_terms.entry(c).or_default();
                    if !list.contains(&t) {
                        list.push(t);
                    }
                }
            }
        }
        self.terms = terms;
    }

    /// 特征：分词得到的 + 句子里出现的词库词。
    fn features(&self, text: &str) -> Vec<(u64, f32)> {
        let mut out = features(text);
        if !self.cjk_terms.is_empty() {
            let lower = text.to_lowercase();
            for (i, c) in lower.char_indices() {
                for t in self.cjk_terms.get(&c).into_iter().flatten() {
                    if lower[i..].starts_with(t.as_str()) {
                        out.push((word_feature(t), 1.0));
                    }
                }
            }
            out.sort_unstable_by_key(|f| f.0);
            out.dedup_by_key(|f| f.0);
        }
        out
    }

    pub fn terms(&self) -> &[String] {
        &self.terms
    }

    /// 和前文相关的历史和词。`partial` 是前文结尾没打完的英文单词（可以为空），词库里以它开头的词也放进来。
    pub fn query(&self, before: &str, partial: &str) -> Personal {
        let start = before
            .char_indices()
            .rev()
            .nth(QUERY_CHARS - 1)
            .map(|(i, _)| i)
            .unwrap_or(0);
        // 结尾的英文单词也当查询词：打完了的（「SenseVoice」）能命中，没打完的（「Sen」）只是对不上，不碍事
        let history = self.search(&before[start..]);

        let mut terms: Vec<String> = Vec::new();
        let p = partial.trim();
        if p.chars().count() >= 2 {
            let pl = p.to_lowercase();
            for t in &self.terms {
                if t.to_lowercase().starts_with(&pl) && !terms.contains(t) {
                    terms.push(t.clone());
                }
            }
        }
        let hist_keys: Vec<String> = history.iter().map(|h| match_key(h)).collect();
        for t in &self.terms {
            let k = match_key(t);
            if k.is_empty() || terms.contains(t) {
                continue;
            }
            if hist_keys.iter().any(|h| h.contains(&k)) {
                terms.push(t.clone());
            }
        }
        terms.truncate(MAX_TERMS);
        Personal { history, terms }
    }

    fn search(&self, q: &str) -> Vec<String> {
        let n = self.docs.len();
        if n == 0 {
            return Vec::new();
        }
        let avg = self.total_len as f32 / n as f32;
        // 每句：(BM25 得分, 命中的特征权重之和)
        let mut scores: HashMap<u32, (f32, f32)> = HashMap::new();
        let mut total = 0f32;
        for (f, gw) in self.features(q) {
            // 历史里没出现过的特征也算进分母（IDF 最大）：前文里只有一小部分对得上的句子不算相关
            let list = self.postings.get(&f);
            let df = list.map_or(0, |l| l.len());
            if n >= 100 && df * 10 > n {
                continue; // 太常见：「我们」「一下」
            }
            let idf = (1.0 + (n as f32 - df as f32 + 0.5) / (df as f32 + 0.5)).ln() * gw;
            total += idf;
            for &d in list.into_iter().flatten() {
                let len = self.doc_len[d as usize] as f32;
                let w = idf * (K1 + 1.0) / (1.0 + K1 * (1.0 - B + B * len / avg));
                let e = scores.entry(d).or_default();
                e.0 += w;
                e.1 += idf;
            }
        }
        // 只沾了前文一小部分的不要：30 个字的前文里碰巧有一个相同的词（「在用」「新的」）不算相关
        scores.retain(|_, (s, m)| *s >= MIN_SCORE && *m >= total * MIN_COVERAGE);
        let best = scores.values().map(|v| v.0).fold(0f32, f32::max);
        if best < MIN_SCORE {
            return Vec::new();
        }
        let mut hits: Vec<(u32, f32)> = scores
            .into_iter()
            .map(|(d, (s, _))| (d, s))
            .filter(|(_, s)| *s >= best * RELATIVE)
            .collect();
        // 分高的先取；同分取新的
        hits.sort_by(|a, b| b.1.total_cmp(&a.1).then(b.0.cmp(&a.0)));
        hits.truncate(TOP_K);
        // 按加入顺序排：同一组结果拼出来的提示词一样
        hits.sort_by_key(|h| h.0);
        hits.into_iter()
            .map(|(d, _)| self.docs[d as usize].clone())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 阶段 0 的虚构个人数据（eval/autocomplete/personal_context.json）。
    fn fixture() -> Retriever {
        let mut r = Retriever::new();
        r.set_terms(
            [
                "SPEXT",
                "Handy",
                "Qwen3-ASR",
                "SenseVoice",
                "TestFlight",
                "灰字联想",
                "老周",
                "飞书",
                "MER",
            ]
            .map(String::from)
            .to_vec(),
        );
        for h in [
            "Qwen3-ASR 1.7B 的评测跑完了，MER 6.9%，比 SenseVoice 好不少",
            "下午和老周对一下 SPEXT 的 M3 排期",
            "TestFlight 的包我今晚传上去",
            "灰字联想的延迟要压到 300 毫秒以内",
            "周会改到周四上午十点，在飞书上开",
            "桌面端还是 fork Handy，Rust 后端改起来方便",
        ] {
            r.add_entry(h);
        }
        r
    }

    #[test]
    fn related_history_is_found() {
        let r = fixture();
        let p = r.query("明天的周会还是在", "");
        assert_eq!(p.history, vec!["周会改到周四上午十点，在飞书上开"]);
        assert_eq!(p.terms, vec!["飞书"]);
        let p = r.query("今晚我把新版本的包传到", "");
        assert_eq!(p.history, vec!["TestFlight 的包我今晚传上去"]);
        assert_eq!(p.terms, vec!["TestFlight"]);
    }

    #[test]
    fn unrelated_context_gets_nothing() {
        let r = fixture();
        for q in [
            "周末要不要一起去爬山？我看天气预报说周六",
            "生日快乐！祝你新的一岁",
            "附件是本月的工作总结，请您",
        ] {
            assert!(r.query(q, "").is_empty(), "{q}: {:?}", r.query(q, ""));
        }
    }

    #[test]
    fn a_half_typed_word_pulls_in_the_term() {
        let r = fixture();
        let p = r.query("默认模型准备用 Qw", " Qw");
        assert_eq!(p.terms, vec!["Qwen3-ASR"]);
    }

    #[test]
    fn a_finished_last_word_is_searched_too() {
        let r = fixture();
        let p = r.query("中文识别比 SenseVoice", "SenseVoice");
        assert_eq!(p.history.len(), 1, "{p:?}");
        assert!(p.history[0].contains("SenseVoice"));
        assert!(p.terms.contains(&"SenseVoice".to_string()));
    }

    #[test]
    fn duplicates_are_kept_once_and_short_bits_are_skipped() {
        let mut r = Retriever::new();
        r.add_entry("周会在飞书上开。周会在飞书上开！好的");
        assert_eq!(r.len(), 1);
        assert_eq!(sentences("好的。嗯"), Vec::<String>::new());
    }

    #[test]
    fn common_features_are_ignored_in_a_big_corpus() {
        let mut r = Retriever::new();
        for i in 0..200 {
            r.add_entry(&format!("我们一下第{i}号任务"));
        }
        r.add_entry("下午和老周对一下排期");
        // 「我们」「一下」出现在一成以上的句子里，不参与；「老周」只有一句
        let p = r.query("我们一下跟老周说", "");
        assert_eq!(p.history, vec!["下午和老周对一下排期"]);
        assert!(r.query("我们一下", "").is_empty());
    }

    #[test]
    fn results_are_in_insertion_order() {
        let mut r = Retriever::new();
        r.set_terms(vec!["飞书".into()]);
        r.add_entry("飞书上开周会");
        r.add_entry("飞书周会的链接");
        for other in [
            "今天天气不错",
            "代码已经合并了",
            "晚上一起吃饭吧",
            "这个报价有点高",
        ] {
            r.add_entry(other);
        }
        let p = r.query("周会用飞书", "");
        assert_eq!(p.history, vec!["飞书上开周会", "飞书周会的链接"]);
    }
}
