//! 内存里的词库索引：拼音候选、直接替换、热词挑选、在一句话里找出用到的词条。
//!
//! 由 [`super::Snapshot`]（数据库里的词条和改正对，加上 Handy 的自定义词）建成，词库变了就重建
//! （几千个词建一次几毫秒）。所有查找都只读，多线程共用一个 `Arc<LexiconIndex>`。

use super::dict::{self, COMMON_FREQ, VERY_COMMON_FREQ};
use super::pinyin::{self, Syllable};
use super::{match_key, PairInfo, Snapshot, Source, TermInfo};
use std::collections::{HashMap, HashSet};

// ---------------------------------------------------------------------------
// 切单元：汉字一个单元，英文词（连同数字、`Node.js`、`GPT-4`、`C++`）一个单元
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub(crate) enum Unit {
    Han { ch: char, readings: Vec<Syllable> },
    Latin(String),
}

#[derive(Debug, Clone)]
pub(crate) struct Tok {
    pub unit: Unit,
    /// 在原文里的字节范围
    pub start: usize,
    pub end: usize,
}

fn is_han(c: char) -> bool {
    crate::text::is_cjk(c)
}

/// 切成若干段（标点、换行处断开；空格不断开，「GPU 服务器」和「GPU服务器」一样）。
pub(crate) fn tokenize(text: &str) -> Vec<Vec<Tok>> {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let mut runs: Vec<Vec<Tok>> = Vec::new();
    let mut run: Vec<Tok> = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let (pos, c) = chars[i];
        if is_han(c) {
            run.push(Tok {
                unit: Unit::Han {
                    ch: c,
                    readings: pinyin::readings(c),
                },
                start: pos,
                end: pos + c.len_utf8(),
            });
            i += 1;
        } else if c.is_ascii_alphanumeric() {
            let start = pos;
            let mut j = i + 1;
            while j < chars.len() {
                let c = chars[j].1;
                let next_alnum = chars
                    .get(j + 1)
                    .is_some_and(|n| n.1.is_ascii_alphanumeric());
                if c.is_ascii_alphanumeric()
                    || (matches!(c, '.' | '-' | '\'' | '_') && next_alnum)
                    || matches!(c, '+' | '#')
                {
                    j += 1;
                } else {
                    break;
                }
            }
            let end = chars.get(j).map(|x| x.0).unwrap_or(text.len());
            run.push(Tok {
                unit: Unit::Latin(text[start..end].to_lowercase()),
                start,
                end,
            });
            i = j;
        } else if c == ' ' || c == '\u{3000}' || c == '\t' {
            i += 1;
        } else {
            if !run.is_empty() {
                runs.push(std::mem::take(&mut run));
            }
            i += 1;
        }
    }
    if !run.is_empty() {
        runs.push(run);
    }
    runs
}

pub(crate) fn units(text: &str) -> Vec<Unit> {
    tokenize(text)
        .into_iter()
        .flatten()
        .map(|t| t.unit)
        .collect()
}

// ---------------------------------------------------------------------------
// 比较两个单元序列
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Cmp {
    /// 字不同的位置数
    diff: usize,
    /// 其中只是近音的
    near: usize,
    /// 同音但声调不一样的
    tone_mismatch: usize,
}

fn compare(a: &[Unit], b: &[&Unit]) -> Option<Cmp> {
    if a.len() != b.len() {
        return None;
    }
    let mut cmp = Cmp::default();
    for (x, y) in a.iter().zip(b) {
        match (x, y) {
            (Unit::Latin(p), Unit::Latin(q)) => {
                if p != q {
                    return None;
                }
            }
            (
                Unit::Han {
                    ch: c1,
                    readings: r1,
                },
                Unit::Han {
                    ch: c2,
                    readings: r2,
                },
            ) => {
                if c1 == c2 {
                    continue;
                }
                cmp.diff += 1;
                let same_base = r1.iter().any(|s| r2.iter().any(|t| s.base == t.base));
                if same_base {
                    let same_tone = r1.iter().any(|s| r2.contains(s));
                    if !same_tone {
                        cmp.tone_mismatch += 1;
                    }
                    continue;
                }
                let near = r1.iter().any(|s| {
                    let f = pinyin::fuzzy(s.base);
                    r2.iter().any(|t| pinyin::fuzzy(t.base) == f)
                });
                if near {
                    cmp.near += 1;
                    cmp.tone_mismatch += 1;
                } else {
                    return None;
                }
            }
            _ => return None,
        }
    }
    Some(cmp)
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Key {
    Sound(String),
    Char(char),
    Latin(String),
}

/// 按读音找词时用的键：汉字的每个读音的近音归一（近音的键是同音的键的超集）。
fn sound_keys(u: &Unit) -> Vec<Key> {
    match u {
        Unit::Latin(w) => vec![Key::Latin(w.clone())],
        Unit::Han { ch, readings } => {
            let mut ks: Vec<Key> = readings
                .iter()
                .map(|r| Key::Sound(pinyin::fuzzy(r.base)))
                .collect();
            ks.dedup();
            if ks.is_empty() {
                ks.push(Key::Char(*ch));
            }
            ks
        }
    }
}

/// 按字找改正对时用的键。
fn exact_key(u: &Unit) -> Key {
    match u {
        Unit::Latin(w) => Key::Latin(w.clone()),
        Unit::Han { ch, .. } => Key::Char(*ch),
    }
}

// ---------------------------------------------------------------------------
// 索引
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct Entry {
    info: TermInfo,
    units: Vec<Unit>,
    han: usize,
    has_latin: bool,
}

#[derive(Debug, Clone)]
struct PairEntry {
    info: PairInfo,
    wrong_units: Vec<Unit>,
    promoted: bool,
}

/// 改正对被否定之后的状态（docs/m2.md「否定之后怎么降级」）。直接替换另外还要满足
/// 工作包 1 的条件（错词不是常用词、读音唯一……），见 [`LexiconIndex::is_promoted`]。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PairStatus {
    /// 次数够、没被否定（或改对的次数远多于被否定的）：可以直接替换
    Replace,
    /// 只提示
    Hint,
    /// 有争议：这句话更像以前改对的句子时才提示
    Contested,
    /// 不再提示（被否定得多、或用户停用了）；同一对的同音候选也不给
    Blocked,
}

/// 一个改正对按次数、否定次数、「总是替换」、停用算出的状态。
pub fn pair_status(p: &PairInfo) -> PairStatus {
    let (c, r) = (p.count, p.rejected);
    if p.disabled {
        return PairStatus::Blocked;
    }
    if c == 0 {
        // 只有否定的改正对（LLM 改错时建的）：压住同一对的同音候选
        return match r {
            0 => PairStatus::Blocked,
            1 => PairStatus::Contested,
            _ => PairStatus::Blocked,
        };
    }
    if r >= c.max(2) {
        return PairStatus::Blocked;
    }
    let replace = if r == 0 {
        c >= PROMOTE_MIN_COUNT || p.confirmed
    } else {
        c >= PROMOTE_MIN_COUNT * (1 + r)
    };
    match (replace, r) {
        (true, _) => PairStatus::Replace,
        (false, 0) => PairStatus::Hint,
        (false, _) => PairStatus::Contested,
    }
}

/// 有争议的改正对：改对时、被否定时的句子里的词（归一化，不含这一对本身）。
#[derive(Debug, Clone, Default)]
struct Contest {
    count: u64,
    rejected: u64,
    examples: Vec<HashSet<String>>,
    counter: Vec<HashSet<String>>,
}

/// 一句话里两字以上的词（jieba 分词，归一化写法）。
fn content_words(text: &str) -> HashSet<String> {
    dict::get()
        .jieba()
        .cut(text, true)
        .into_iter()
        .filter(|t| {
            t.word.chars().count() >= 2 && t.word.chars().any(|c| c.is_alphanumeric() || is_han(c))
        })
        .map(|t| match_key(t.word))
        .collect()
}

/// 读音关系。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Relation {
    /// 无声调拼音相同（多音字有一个读音对上就算）
    Homophone,
    /// 有一个字只是近音（z/zh 之类）
    NearHomophone,
    /// 读音不同，但有「错词 → 对词」的改正记录
    Corrected,
}

/// 一条候选：原文里 `start..end`（字节）这段可能应该是 `suggestion`。
#[derive(Debug, Clone, PartialEq)]
pub struct Candidate {
    pub start: usize,
    pub end: usize,
    pub original: String,
    pub suggestion: String,
    pub relation: Relation,
    /// 声调也完全一样
    pub tone_exact: bool,
    /// 候选词用过几次（各设备求和）
    pub uses: u64,
    /// 原文这个词本身也在词库里时，它用过几次
    pub original_uses: u64,
    /// 用户把原文改成候选改过几次
    pub corrected: u64,
    /// 原文本身是常用词（词典词频 ≥ COMMON_FREQ，例如「借口」「推力」）：提示里要告诉 LLM
    pub original_common: bool,
    /// 用户把「候选」改回「原文」过几次（这一对被否定的次数）
    pub rejected: u64,
    pub score: f64,
}

/// 规则层直接替换了哪些。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Replacement {
    pub wrong: String,
    pub right: String,
}

#[derive(Debug, Default)]
pub struct LexiconIndex {
    entries: Vec<Entry>,
    by_sound: HashMap<Key, Vec<usize>>,
    by_key: HashMap<String, usize>,
    pairs: Vec<PairEntry>,
    pairs_by_first: HashMap<Key, Vec<usize>>,
    /// 说话人常说的话题词（词库的词 + 历史里出现过的不太常用的词），归一化后的写法
    topic: HashSet<String>,
    /// 不再提示的（错词, 对词），归一化后的写法
    blocked: HashSet<(String, String)>,
    /// 有争议的（错词, 对词）
    contested: HashMap<(String, String), Contest>,
}

/// 一句里最多给 LLM 几条候选。
pub const MAX_HINTS: usize = 5;

/// 直接替换要求的改正次数（各设备求和）。用户选了「总是替换」的不看次数。
pub const PROMOTE_MIN_COUNT: u64 = 3;

/// 近音候选要求的证据：候选词至少用过几次（或有改正记录、或是手动添加的）。
pub const NEAR_MIN_USES: u64 = 3;

/// 比较「原文已有的词」和「候选词」谁更像说话人要说的：用户用过一次，相当于通用词典里多少词频。
/// 见 [`LexiconIndex::plausible`]。
pub const USE_AS_FREQ: f64 = 200.0;
/// 原文不是词时，换成候选后切分的对数概率至少要高多少（自然对数）。
pub const MIN_GAIN: f64 = 3.0;

impl LexiconIndex {
    pub fn build(snapshot: &Snapshot) -> Self {
        let mut idx = LexiconIndex::default();
        let d = dict::get();
        // 历史里出现过的词只算不太常用的（「吃饭」「中午」谁都说）；词库里的词已经过了区分度的筛选，都算
        idx.topic = snapshot
            .topic
            .iter()
            .filter(|w| d.freq(w) < VERY_COMMON_FREQ && w.chars().count() >= 2)
            .chain(snapshot.terms.iter().map(|t| &t.term))
            .map(|w| match_key(w))
            .collect();
        for info in &snapshot.terms {
            let key = match_key(&info.term);
            if key.is_empty() {
                continue;
            }
            if let Some(&i) = idx.by_key.get(&key) {
                // 同一个词出现两次（数据库里一份、Handy 的自定义词一份）：用次数合并
                let e = &mut idx.entries[i];
                e.info.uses += info.uses;
                if matches!(info.source, Source::Manual) {
                    e.info.weight = e.info.weight.max(info.weight);
                }
                continue;
            }
            let units = units(&info.term);
            if units.is_empty() {
                continue;
            }
            let han = units
                .iter()
                .filter(|u| matches!(u, Unit::Han { .. }))
                .count();
            let has_latin = units.iter().any(|u| matches!(u, Unit::Latin(_)));
            let i = idx.entries.len();
            for k in sound_keys(&units[0]) {
                idx.by_sound.entry(k).or_default().push(i);
            }
            idx.by_key.insert(key, i);
            idx.entries.push(Entry {
                info: info.clone(),
                units,
                han,
                has_latin,
            });
        }
        for info in &snapshot.pairs {
            let wrong_units = units(&info.wrong);
            let key = (match_key(&info.wrong), match_key(&info.right));
            if wrong_units.is_empty() || key.0 == key.1 {
                continue;
            }
            match pair_status(info) {
                PairStatus::Blocked => {
                    idx.blocked.insert(key);
                    continue;
                }
                PairStatus::Contested => {
                    let words = |list: &[String]| -> Vec<HashSet<String>> {
                        list.iter()
                            .map(|t| {
                                let mut w = content_words(t);
                                w.remove(&key.0);
                                w.remove(&key.1);
                                w
                            })
                            .collect()
                    };
                    idx.contested.insert(
                        key.clone(),
                        Contest {
                            count: info.count,
                            rejected: info.rejected,
                            examples: words(&info.examples),
                            counter: words(&info.counter_examples),
                        },
                    );
                    if info.count == 0 {
                        continue;
                    }
                }
                PairStatus::Replace | PairStatus::Hint => {}
            }
            let i = idx.pairs.len();
            idx.pairs_by_first
                .entry(exact_key(&wrong_units[0]))
                .or_default()
                .push(i);
            idx.pairs.push(PairEntry {
                info: info.clone(),
                wrong_units,
                promoted: false,
            });
        }
        for i in 0..idx.pairs.len() {
            idx.pairs[i].promoted = idx.promotable(&idx.pairs[i]);
        }
        idx
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty() && self.pairs.is_empty()
    }

    pub fn term_count(&self) -> usize {
        self.entries.len()
    }

    fn uses_of(&self, text: &str) -> Option<u64> {
        self.by_key
            .get(&match_key(text))
            .map(|&i| self.entries[i].info.uses)
    }

    /// 直接替换的条件，见 docs/m2.md「升级为直接替换的条件」。第 5 条（不拆别的词）在替换时看。
    fn promotable(&self, p: &PairEntry) -> bool {
        // 1. 确认过，且没被否定（被否定过的要改对的次数远多于否定，见 [`pair_status`]）
        if pair_status(&p.info) != PairStatus::Replace {
            return false;
        }
        // 4. 至少两个汉字（纯英文的错词可能就是英文原话）
        let han = p
            .wrong_units
            .iter()
            .filter(|u| matches!(u, Unit::Han { .. }))
            .count();
        if han < 2 {
            return false;
        }
        // 2. 错词不是常用词，也不是用户自己的词
        let wrong_plain: String = p.info.wrong.split_whitespace().collect();
        if dict::get().freq(&wrong_plain) >= COMMON_FREQ || self.uses_of(&p.info.wrong).is_some() {
            return false;
        }
        // 3. 读音唯一：词库里和错词同音的词只有对词一个
        let right_key = match_key(&p.info.right);
        let wrong_refs: Vec<&Unit> = p.wrong_units.iter().collect();
        for e in &self.entries {
            if let Some(c) = compare(&e.units, &wrong_refs) {
                if c.near == 0 && match_key(&e.info.term) != right_key {
                    return false;
                }
            }
        }
        true
    }

    /// `text` 里除了 `[start, end)` 这一段，有没有说话人常说的话题词（候选词本身不算）。
    fn on_topic(&self, text: &str, start: usize, end: usize, suggestion: &str) -> bool {
        let skip = match_key(suggestion);
        let mut at = 0;
        dict::get().jieba().cut(text, true).into_iter().any(|t| {
            let (s, e) = (at, at + t.word.len());
            at = e;
            if e > start && s < end {
                return false;
            }
            let key = match_key(t.word);
            key != skip && self.topic.contains(&key)
        })
    }

    /// 有争议的改正对：这句话（去掉这一处）和以前改对的句子共有的词，比和被否定的句子共有的多，才提示；
    /// 一样多时，改对的次数多于否定才提示，否则看这句话里有没有说话人常说的话题词。
    fn context_favors(&self, ct: &Contest, text: &str, c: &Candidate) -> bool {
        let mut words = content_words(&format!("{}{}", &text[..c.start], &text[c.end..]));
        words.remove(&match_key(&c.original));
        words.remove(&match_key(&c.suggestion));
        let best = |list: &[HashSet<String>]| {
            list.iter()
                .map(|w| w.intersection(&words).count())
                .max()
                .unwrap_or(0)
        };
        let (pos, neg) = (best(&ct.examples), best(&ct.counter));
        match pos.cmp(&neg) {
            std::cmp::Ordering::Greater => true,
            std::cmp::Ordering::Less => false,
            // 上下文看不出来：改对的次数多于否定就提示，否则退回话题门槛
            std::cmp::Ordering::Equal => {
                ct.count > ct.rejected || self.on_topic(text, c.start, c.end, &c.suggestion)
            }
        }
    }

    /// 改正对是否满足直接替换的条件（界面显示用）。
    pub fn is_promoted(&self, pair_id: &str) -> bool {
        self.pairs
            .iter()
            .any(|p| p.info.id == pair_id && p.promoted)
    }

    /// 在 `text` 里找同音、近音候选和有改正记录的词，按证据排序，最多 `max` 条。
    pub fn candidates(&self, text: &str, max: usize) -> Vec<Candidate> {
        let mut out: Vec<Candidate> = Vec::new();
        if self.is_empty() || max == 0 {
            return out;
        }
        for run in tokenize(text) {
            for p in 0..run.len() {
                let mut seen: Vec<usize> = Vec::new();
                for k in sound_keys(&run[p].unit) {
                    let Some(list) = self.by_sound.get(&k) else {
                        continue;
                    };
                    for &i in list {
                        if seen.contains(&i) {
                            continue;
                        }
                        seen.push(i);
                        let e = &self.entries[i];
                        let l = e.units.len();
                        if e.han < 2 || p + l > run.len() {
                            continue;
                        }
                        let window: Vec<&Unit> = run[p..p + l].iter().map(|t| &t.unit).collect();
                        let Some(c) = compare(&e.units, &window) else {
                            continue;
                        };
                        if c.diff == 0 || c.near > 1 {
                            continue;
                        }
                        let (start, end) = (run[p].start, run[p + l - 1].end);
                        let original = &text[start..end];
                        let corrected = self.pair_count(original, &e.info.term);
                        let manual = matches!(e.info.source, Source::Manual);
                        if c.near > 0 && e.info.uses < NEAR_MIN_USES && corrected == 0 && !manual {
                            continue;
                        }
                        out.push(Candidate {
                            start,
                            end,
                            original: original.to_string(),
                            suggestion: e.info.term.clone(),
                            relation: if c.near > 0 {
                                Relation::NearHomophone
                            } else {
                                Relation::Homophone
                            },
                            tone_exact: c.tone_mismatch == 0,
                            uses: e.info.uses,
                            original_uses: self.uses_of(original).unwrap_or(0),
                            corrected,
                            original_common: false,
                            rejected: 0,
                            score: 0.0,
                        });
                    }
                }
                // 改正对：错词在原文里原样出现（读音不同的也算，例如英文被识别成别的词）
                if let Some(list) = self.pairs_by_first.get(&exact_key(&run[p].unit)) {
                    for &i in list {
                        let pe = &self.pairs[i];
                        let l = pe.wrong_units.len();
                        if p + l > run.len() {
                            continue;
                        }
                        let window: Vec<&Unit> = run[p..p + l].iter().map(|t| &t.unit).collect();
                        if compare(&pe.wrong_units, &window).is_none_or(|c| c.diff > 0) {
                            continue;
                        }
                        let (start, end) = (run[p].start, run[p + l - 1].end);
                        if let Some(c) = out.iter_mut().find(|c| {
                            c.start == start
                                && c.end == end
                                && match_key(&c.suggestion) == match_key(&pe.info.right)
                        }) {
                            c.corrected = c.corrected.max(pe.info.count.max(1));
                            continue;
                        }
                        out.push(Candidate {
                            start,
                            end,
                            original: text[start..end].to_string(),
                            suggestion: pe.info.right.clone(),
                            relation: Relation::Corrected,
                            tone_exact: false,
                            uses: self.uses_of(&pe.info.right).unwrap_or(0),
                            original_uses: self.uses_of(&text[start..end]).unwrap_or(0),
                            corrected: pe.info.count.max(1),
                            original_common: false,
                            rejected: 0,
                            score: 0.0,
                        });
                    }
                }
            }
        }
        if !out.is_empty() {
            // 被否定得多、或停用的：不给
            out.retain(|c| {
                !self
                    .blocked
                    .contains(&(match_key(&c.original), match_key(&c.suggestion)))
            });
            out.retain(|c| self.plausible(c, text));
            // 有争议的：这句话更像以前改对的句子时才给
            for c in &mut out {
                if let Some(ct) = self
                    .contested
                    .get(&(match_key(&c.original), match_key(&c.suggestion)))
                {
                    c.rejected = ct.rejected;
                }
            }
            out.retain(|c| {
                self.contested
                    .get(&(match_key(&c.original), match_key(&c.suggestion)))
                    .is_none_or(|ct| self.context_favors(ct, text, c))
            });
            let d = dict::get();
            for c in &mut out {
                c.original_common = d.is_common(&c.original);
            }
            // 原文本身是常用词（「借口」「上限」「推力」）又没有改正记录的：这句话里还得有说话人常说的
            // 话题词（「推力的时候显存不够」里的「显存」），才提示。小模型看到提示基本照换，
            // 只靠提示词拦不住（docs/m2.md「提示词迭代」）。
            if out.iter().any(|c| c.original_common && c.corrected == 0) {
                let on_topic = |c: &Candidate| self.on_topic(text, c.start, c.end, &c.suggestion);
                out.retain(|c| !c.original_common || c.corrected > 0 || on_topic(c));
            }
            // 被一条更长的候选整个盖住的短候选不要（「来不急」→「来不及」在，就不要「不急」→「不齐」）
            let spans: Vec<(usize, usize)> = out.iter().map(|c| (c.start, c.end)).collect();
            out.retain(|c| {
                !spans
                    .iter()
                    .any(|&(s, e)| s <= c.start && e >= c.end && (s, e) != (c.start, c.end))
            });
        }
        for c in &mut out {
            let weight = self
                .by_key
                .get(&match_key(&c.suggestion))
                .map(|&i| self.entries[i].info.weight)
                .unwrap_or(1.0);
            let mut s = (1.0 + c.uses as f64).ln() * weight + 2.0 * (1.0 + c.corrected as f64).ln();
            if c.tone_exact {
                s += 0.5;
            }
            if c.relation == Relation::NearHomophone {
                s -= 1.0;
            }
            s -= 0.5 * (1.0 + c.original_uses as f64).ln();
            c.score = s;
        }
        out.sort_by(|a, b| {
            b.score
                .partial_cmp(&a.score)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(a.start.cmp(&b.start))
        });
        // 同一段最多两个候选
        let mut per_span: HashMap<(usize, usize), usize> = HashMap::new();
        out.retain(|c| {
            let n = per_span.entry((c.start, c.end)).or_default();
            *n += 1;
            *n <= 2
        });
        out.truncate(max);
        out
    }

    /// 用户用过的词的「词频」：通用词典的词频加上使用证据（用过一次算 [`USE_AS_FREQ`]）。
    fn personal_freq(&self, w: &str) -> f64 {
        f64::from(dict::get().freq(w)) + self.uses_of(w).unwrap_or(0) as f64 * USE_AS_FREQ
    }

    /// 一段汉字按「个人化的一元语言模型」切分时最好的对数概率（每个词的概率按 [`Self::personal_freq`]）。
    fn seg_score(&self, chars: &[char]) -> f64 {
        let total = dict::get().total() as f64;
        let n = chars.len();
        let mut best = vec![f64::NEG_INFINITY; n + 1];
        best[0] = 0.0;
        for i in 0..n {
            if best[i] == f64::NEG_INFINITY {
                continue;
            }
            for l in 1..=6.min(n - i) {
                let w: String = chars[i..i + l].iter().collect();
                let mut f = self.personal_freq(&w);
                if f == 0.0 {
                    if l > 1 {
                        continue;
                    }
                    f = 1.0;
                }
                let s = best[i] + (f / total).ln();
                if s > best[i + l] {
                    best[i + l] = s;
                }
            }
        }
        best[n]
    }

    /// 这条候选值不值得交给 LLM：过滤掉随机撞上读音的词（「开个新会话」里的「开个」→「凯歌」）。
    ///
    /// - 有改正记录的：给。
    /// - 原文这段本身是词（词典里有，或用户用过）：候选词的个人化词频要比它高（「绘画」1884 对「会话」
    ///   0 + 用过 37 次 × 200，给；「那个」14550 对「内阁」，不给），并且换了以后整段的切分不能更差。
    /// - 原文这段不是词（「会画」「来不急」「电闹」）：换成候选词后，前后各 4 个字的切分概率要明显变好
    ///   （对数概率至少高 [`MIN_GAIN`]）。几个单字拼成一个词本来就会变好一点，所以门槛不是 0。
    fn plausible(&self, c: &Candidate, text: &str) -> bool {
        if c.corrected > 0 {
            return true;
        }
        let han = |s: &str| -> Vec<char> { s.chars().filter(|ch| is_han(*ch)).collect() };
        let left: Vec<char> = {
            let v: Vec<char> = text[..c.start]
                .chars()
                .rev()
                .take_while(|ch| is_han(*ch))
                .take(4)
                .collect();
            v.into_iter().rev().collect()
        };
        let right: Vec<char> = text[c.end..]
            .chars()
            .take_while(|ch| is_han(*ch))
            .take(4)
            .collect();
        let (o, sgg) = (han(&c.original), han(&c.suggestion));
        let before = self.seg_score(&[left.as_slice(), &o, &right].concat());
        let after = self.seg_score(&[left.as_slice(), &sgg, &right].concat());
        let gain = after - before;
        let o_word: String = o.iter().collect();
        let s_word: String = sgg.iter().collect();
        let o_freq = self.personal_freq(&o_word);
        if o_freq > 0.0 {
            self.personal_freq(&s_word) > o_freq && gain > 0.0
        } else {
            gain >= MIN_GAIN
        }
    }

    fn pair_count(&self, wrong: &str, right: &str) -> u64 {
        let (w, r) = (match_key(wrong), match_key(right));
        self.pairs
            .iter()
            .filter(|p| match_key(&p.info.wrong) == w && match_key(&p.info.right) == r)
            .map(|p| p.info.count.max(1))
            .max()
            .unwrap_or(0)
    }

    /// 规则层的直接替换：只用满足全部条件的改正对，见 docs/m2.md。
    pub fn apply_replacements(&self, text: &str) -> (String, Vec<Replacement>) {
        let mut applied = Vec::new();
        if !self.pairs.iter().any(|p| p.promoted) {
            return (text.to_string(), applied);
        }
        let mut cuts: Vec<(usize, usize, &str)> = Vec::new();
        for run in tokenize(text) {
            let mut p = 0;
            while p < run.len() {
                let mut hit = None;
                if let Some(list) = self.pairs_by_first.get(&exact_key(&run[p].unit)) {
                    for &i in list {
                        let pe = &self.pairs[i];
                        let l = pe.wrong_units.len();
                        if !pe.promoted || p + l > run.len() {
                            continue;
                        }
                        let window: Vec<&Unit> = run[p..p + l].iter().map(|t| &t.unit).collect();
                        if compare(&pe.wrong_units, &window).is_none_or(|c| c.diff > 0) {
                            continue;
                        }
                        let (start, end) = (run[p].start, run[p + l - 1].end);
                        if breaks_common_word(text, start, end, &pe.info.right) {
                            continue;
                        }
                        hit = Some((l, start, end, pe));
                        break;
                    }
                }
                if let Some((l, start, end, pe)) = hit {
                    cuts.push((start, end, pe.info.right.as_str()));
                    applied.push(Replacement {
                        wrong: text[start..end].to_string(),
                        right: pe.info.right.clone(),
                    });
                    p += l;
                } else {
                    p += 1;
                }
            }
        }
        let mut out = String::with_capacity(text.len());
        let mut at = 0;
        for (start, end, right) in cuts {
            out.push_str(&text[at..start]);
            out.push_str(right);
            at = end;
        }
        out.push_str(&text[at..]);
        (out, applied)
    }

    /// 这段文字里原样出现的、不含汉字的词条（产品名、英文术语），按词库的写法返回。翻译时要原样保留（M4）。
    /// 不分大小写；英文按整词匹配（「AI」不算出现在「maintain」里）。
    pub fn latin_terms_in(&self, text: &str) -> Vec<String> {
        let lower = text.to_lowercase();
        let mut out: Vec<String> = Vec::new();
        for e in &self.entries {
            let t = e.info.term.trim();
            if e.han > 0 || t.chars().count() < 2 || !t.chars().any(|c| c.is_alphanumeric()) {
                continue;
            }
            if out.iter().any(|o| o.eq_ignore_ascii_case(t)) {
                continue;
            }
            let tl = t.to_lowercase();
            let found = lower.match_indices(&tl).any(|(i, m)| {
                let before = lower[..i].chars().next_back();
                let after = lower[i + m.len()..].chars().next();
                let edge = |c: Option<char>| c.is_none_or(|c| !c.is_ascii_alphanumeric());
                edge(before) && edge(after)
            });
            if found {
                out.push(t.to_string());
            }
        }
        out
    }

    /// 这句话里原样出现的词条（给使用次数 +1 用），返回词条 id（Handy 的自定义词没有 id，不返回）。
    pub fn present_terms(&self, text: &str) -> Vec<String> {
        let mut ids: Vec<String> = Vec::new();
        for run in tokenize(text) {
            for p in 0..run.len() {
                for k in sound_keys(&run[p].unit) {
                    let Some(list) = self.by_sound.get(&k) else {
                        continue;
                    };
                    for &i in list {
                        let e = &self.entries[i];
                        let l = e.units.len();
                        if p + l > run.len() || e.info.id.is_empty() {
                            continue;
                        }
                        let window: Vec<&Unit> = run[p..p + l].iter().map(|t| &t.unit).collect();
                        if compare(&e.units, &window).is_some_and(|c| c.diff == 0)
                            && !ids.contains(&e.info.id)
                        {
                            ids.push(e.info.id.clone());
                        }
                    }
                }
            }
        }
        ids
    }

    /// 挑热词：识别容易错的词，按使用次数、最近使用（半衰期 30 天）、权重排序，最多 `limit` 个。
    /// `exclude` 里的词（Handy 的自定义词，已经单独传了）不重复给。见 docs/m2.md「识别时的热词」。
    pub fn hotwords(&self, limit: usize, now_ms: i64, exclude: &[String]) -> Vec<String> {
        let excluded: Vec<String> = exclude.iter().map(|w| match_key(w)).collect();
        let mut scored: Vec<(f64, &str)> = self
            .entries
            .iter()
            .filter(|e| !e.info.id.is_empty())
            .filter(|e| !excluded.contains(&match_key(&e.info.term)))
            .filter_map(|e| {
                let difficulty = hotword_difficulty(e)?;
                let last = e.info.last_used_at.unwrap_or(e.info.created_at);
                let age_days = ((now_ms - last).max(0) as f64) / 86_400_000.0;
                let decay = 0.5f64.powf(age_days / 30.0);
                let uses = e.info.uses.max(1) as f64;
                Some((
                    (1.0 + uses.ln()) * decay * e.info.weight * difficulty,
                    e.info.term.as_str(),
                ))
            })
            .collect();
        scored.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
        scored
            .into_iter()
            .take(limit)
            .map(|(_, t)| t.to_string())
            .collect()
    }
}

/// 识别有多容易把这个词弄错：写法特别的英文词和中英混合的词 2、词典外的中文词 1.5、
/// 不常用的中文词 1.2、常用的 1、普通小写英文词 0.8（Qwen3-ASR 认得常见英文词，传进去只占位置）。
/// 单字、一个字母的英文、很常用的中文词（词频 ≥ 1000，「时候」「电脑」，识别本来就对，
/// 传进去只会增加误插入）不当热词（`None`）。
fn hotword_difficulty(e: &Entry) -> Option<f64> {
    if e.has_latin {
        let letters: usize = e
            .units
            .iter()
            .map(|u| match u {
                Unit::Latin(w) => w.chars().filter(|c| c.is_ascii_alphabetic()).count(),
                Unit::Han { .. } => 2,
            })
            .sum();
        if letters < 2 {
            return None;
        }
        // 写法特别的（大小写混合、全大写缩写、带数字或符号）最容易被识别错；普通小写英文词次之
        let special = e.info.term.chars().skip(1).any(|c| c.is_ascii_uppercase())
            || e.info
                .term
                .chars()
                .any(|c| c.is_ascii_digit() || ".-+#".contains(c))
            || e.han > 0;
        return Some(if special { 2.0 } else { 0.8 });
    }
    if e.han < 2 {
        return None;
    }
    let plain: String = e.info.term.split_whitespace().collect();
    let f = dict::get().freq(&plain);
    if f >= dict::VERY_COMMON_FREQ {
        return None;
    }
    Some(if f == 0 {
        1.5
    } else if f < COMMON_FREQ {
        1.2
    } else {
        1.0
    })
}

/// 把 `text[start..end]` 换成 `right` 会不会拆坏跨在边界上的词（「电闹钟」里的「闹钟」）。
/// 换之前跨边界的词（裁过的词典里有的，「闹钟」词频只有 61，所以不只看常用词），
/// 换之后对应的那几个字不再是词，就算拆坏。
fn breaks_common_word(text: &str, start: usize, end: usize, right: &str) -> bool {
    let before: Vec<char> = text[..start].chars().collect();
    let wrong: Vec<char> = text[start..end].chars().collect();
    let after: Vec<char> = text[end..].chars().collect();
    let right: Vec<char> = right.chars().collect();
    let old: Vec<char> = [before.as_slice(), &wrong, &after].concat();
    let (s, e, rl) = (before.len(), before.len() + wrong.len(), right.len());
    let d = dict::get();
    for a in s.saturating_sub(3)..e {
        for len in 2..=4usize {
            let c = a + len;
            let crosses = (a < s && c > s) || (a < e && c > e);
            if !crosses || c > old.len() {
                continue;
            }
            let span: String = old[a..c].iter().collect();
            if !span.chars().all(is_han) || d.freq(&span) == 0 {
                continue;
            }
            let replaced: String = if a < s && c > e {
                before[a..]
                    .iter()
                    .chain(&right)
                    .chain(&after[..c - e])
                    .collect()
            } else if a < s {
                before[a..]
                    .iter()
                    .chain(&right[..(c - s).min(rl)])
                    .collect()
            } else {
                right[rl - (e - a).min(rl)..]
                    .iter()
                    .chain(&after[..c - e])
                    .collect()
            };
            if d.freq(&replaced) == 0 {
                return true;
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexicon::PairSource;

    fn term(t: &str, uses: u64) -> TermInfo {
        TermInfo {
            id: format!("id-{t}"),
            term: t.into(),
            source: Source::History,
            weight: 1.0,
            uses,
            last_used_at: None,
            created_at: 0,
        }
    }

    fn pair(w: &str, r: &str, count: u64) -> PairInfo {
        PairInfo {
            id: format!("p-{w}"),
            wrong: w.into(),
            right: r.into(),
            count,
            confirmed: false,
            source: PairSource::Manual,
            ..Default::default()
        }
    }

    fn index(terms: Vec<TermInfo>, pairs: Vec<PairInfo>) -> LexiconIndex {
        LexiconIndex::build(&Snapshot {
            terms,
            pairs,
            topic: Vec::new(),
        })
    }

    #[test]
    fn finds_homophones_in_the_lexicon() {
        let idx = index(vec![term("会话", 37), term("部署", 5)], vec![]);
        let c = idx.candidates("这个会画的上下文太长了", 5);
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].original, "会画");
        assert_eq!(c[0].suggestion, "会话");
        assert_eq!(c[0].relation, Relation::Homophone);
        assert!(c[0].tone_exact);
        assert_eq!(c[0].uses, 37);
        // 声调不同也算同音
        let c = idx.candidates("先把代码不输到测试环境", 5);
        assert_eq!(c[0].suggestion, "部署");
        assert!(!c[0].tone_exact);
    }

    #[test]
    fn the_word_itself_is_not_a_candidate() {
        let idx = index(vec![term("会话", 3)], vec![]);
        assert!(idx.candidates("这个会话太长了", 5).is_empty());
        assert_eq!(idx.present_terms("这个会话太长了"), vec!["id-会话"]);
    }

    #[test]
    fn finds_latin_terms_to_keep_when_translating() {
        let idx = index(
            vec![
                term("SPEXT", 3),
                term("Qwen3-ASR", 1),
                term("AI", 1),
                term("会话", 3),
            ],
            vec![],
        );
        assert_eq!(
            idx.latin_terms_in("用 spext 跑 Qwen3-ASR 的会话，maintain"),
            vec!["SPEXT", "Qwen3-ASR"]
        );
        assert_eq!(idx.latin_terms_in("AI 写的"), vec!["AI"]);
    }

    #[test]
    fn chance_collisions_are_filtered() {
        // 「开个」和「凯歌」同音，但「开个新会话」讲得通，换了也不会更像一句话
        let idx = index(vec![term("凯歌", 3), term("内阁", 9)], vec![]);
        assert!(idx.candidates("要开个新会话", 5).is_empty());
        // 「那个」是很常用的词
        assert!(idx.candidates("还有那个问题", 5).is_empty());
        // 真的错字照样给
        let idx = index(vec![term("来不及", 3), term("不齐", 3)], vec![]);
        let c = idx.candidates("不然就来不急了", 5);
        assert_eq!(c.len(), 1, "{c:?}");
        assert_eq!(c[0].suggestion, "来不及");
    }

    #[test]
    fn single_characters_are_not_matched() {
        let idx = index(vec![term("画", 30)], vec![]);
        assert!(idx.candidates("会话", 5).is_empty());
    }

    #[test]
    fn near_homophones_need_evidence_and_only_one_char() {
        // zh/z：「支持」识别成「资持」
        let weak = index(vec![term("支持", 1)], vec![]);
        assert!(weak.candidates("我们资持这个方案", 5).is_empty());
        let strong = index(vec![term("支持", 5)], vec![]);
        let c = strong.candidates("我们资持这个方案", 5);
        assert_eq!(c[0].relation, Relation::NearHomophone);
        // 两个字都只是近音：不给
        let idx = index(vec![term("知识", 50)], vec![]);
        assert!(idx.candidates("资司", 5).is_empty());
    }

    #[test]
    fn a_common_original_word_needs_a_correction_or_the_topic() {
        let idx = |topic: &[&str]| {
            LexiconIndex::build(&Snapshot {
                terms: vec![term("推理", 20)],
                pairs: vec![],
                topic: topic.iter().map(|w| w.to_string()).collect(),
            })
        };
        // 「推力」本身是常用词，句子里没有说话人常说的话题词：不提示
        assert!(idx(&[]).candidates("火箭发动机的推力不够", 5).is_empty());
        assert!(idx(&["显存"])
            .candidates("火箭发动机的推力不够", 5)
            .is_empty());
        // 句子里有「显存」：提示
        let c = idx(&["显存"]).candidates("推力的时候显存不够", 5);
        assert_eq!(c[0].suggestion, "推理");
        assert!(c[0].original_common);
        // 有改正记录：不看话题
        let with_pair = index(vec![term("推理", 20)], vec![pair("推力", "推理", 1)]);
        assert!(!with_pair.candidates("火箭发动机的推力不够", 5).is_empty());
    }

    #[test]
    fn mixed_terms_match_by_unit() {
        let idx = index(vec![term("GPU 服务器", 4)], vec![]);
        let c = idx.candidates("那台gpu夫务器又挂了", 5);
        assert_eq!(c[0].original, "gpu夫务器");
        assert_eq!(c[0].suggestion, "GPU 服务器");
        assert!(idx.candidates("那台CPU夫务器又挂了", 5).is_empty());
    }

    #[test]
    fn evidence_includes_corrections_and_the_original_word() {
        let idx = index(
            vec![term("会话", 37), term("绘画", 2)],
            vec![pair("绘画", "会话", 4)],
        );
        let c = idx.candidates("这个绘画太长了", 5);
        let top = &c[0];
        assert_eq!(top.suggestion, "会话");
        assert_eq!(top.corrected, 4);
        assert_eq!(top.original_uses, 2);
    }

    #[test]
    fn correction_pairs_give_candidates_even_without_the_same_sound() {
        let idx = index(vec![], vec![pair("how work", "hardware", 2)]);
        let c = idx.candidates("这个 How work 有问题", 5);
        assert_eq!(c[0].relation, Relation::Corrected);
        assert_eq!(c[0].suggestion, "hardware");
        assert_eq!(c[0].original, "How work");
    }

    #[test]
    fn rejections_demote_then_block_a_pair() {
        let mut p = pair("电闹", "电脑", 3);
        assert_eq!(pair_status(&p), PairStatus::Replace);
        p.rejected = 1;
        assert_eq!(pair_status(&p), PairStatus::Contested);
        p.count = 6;
        assert_eq!(pair_status(&p), PairStatus::Replace);
        p.count = 3;
        p.rejected = 3;
        assert_eq!(pair_status(&p), PairStatus::Blocked);
        // 「总是替换」的也一样：否定一次就退回只提示
        let mut q = pair("电闹", "电脑", 1);
        q.confirmed = true;
        assert_eq!(pair_status(&q), PairStatus::Replace);
        q.rejected = 1;
        assert_eq!(pair_status(&q), PairStatus::Contested);
        q.rejected = 2;
        assert_eq!(pair_status(&q), PairStatus::Blocked);
        q.disabled = true;
        assert_eq!(pair_status(&q), PairStatus::Blocked);
        // 只有否定的
        let mut n = pair("会画", "会话", 0);
        n.rejected = 1;
        assert_eq!(pair_status(&n), PairStatus::Contested);
        n.rejected = 2;
        assert_eq!(pair_status(&n), PairStatus::Blocked);

        let idx = index(vec![], vec![pair("电闹", "电脑", 3)]);
        assert_eq!(idx.apply_replacements("带电闹").0, "带电脑");
        let mut r = pair("电闹", "电脑", 3);
        r.rejected = 1;
        r.examples = vec!["记得带电脑去公司".into()];
        let idx = index(vec![], vec![r]);
        // 不再直接替换，但和改对的句子像时仍提示
        assert_eq!(idx.apply_replacements("带电闹").0, "带电闹");
        assert_eq!(idx.candidates("明天带电闹去公司", 5).len(), 1);
        // 和正例、反例都不像：改对 3 次多于否定 1 次，照样提示
        assert_eq!(idx.candidates("电闹声太吵", 5).len(), 1);
        // 改对和否定一样多、上下文也看不出来、没有话题词：不提示
        let mut e = pair("电闹", "电脑", 1);
        e.rejected = 1;
        e.examples = vec!["记得带电脑去公司".into()];
        e.counter_examples = vec!["电闹钟没电了".into()];
        let idx = index(vec![], vec![e]);
        assert!(idx.candidates("电闹声太吵", 5).is_empty());
        assert_eq!(idx.candidates("明天带电闹去公司", 5).len(), 1);
    }

    #[test]
    fn contested_pairs_follow_the_context() {
        let mut p = pair("登陆", "登录", 2);
        p.rejected = 1;
        p.examples = vec!["登陆以后要跳到首页".into(), "用户登陆失败要提示".into()];
        p.counter_examples = vec!["台风明天在福建登陆".into()];
        let idx = index(vec![term("登录", 8)], vec![p]);
        assert!(idx.candidates("台风预计今晚在广东登陆", 5).is_empty());
        let c = idx.candidates("登陆以后要跳到用户首页", 5);
        assert_eq!(c.len(), 1, "{c:?}");
        assert_eq!((c[0].suggestion.as_str(), c[0].rejected), ("登录", 1));
    }

    #[test]
    fn blocked_pairs_silence_the_same_homophone() {
        assert!(!index(vec![term("会话", 37)], vec![])
            .candidates("这个会画太长了", 5)
            .is_empty());
        let mut n = pair("会画", "会话", 0);
        n.rejected = 2;
        let idx = index(vec![term("会话", 37)], vec![n.clone()]);
        assert!(idx.candidates("这个会画太长了", 5).is_empty());
        n.rejected = 0;
        n.count = 2;
        n.disabled = true;
        let idx = index(vec![term("会话", 37)], vec![n]);
        assert!(idx.candidates("这个会画太长了", 5).is_empty());
    }

    #[test]
    fn promotion_is_conservative() {
        // 次数够、错词不是常用词、读音唯一：直接替换
        let idx = index(vec![term("电脑", 10)], vec![pair("电闹", "电脑", 3)]);
        let (t, r) = idx.apply_replacements("你记得带电闹");
        assert_eq!(t, "你记得带电脑");
        assert_eq!(r.len(), 1);
        // 次数不够
        let idx = index(vec![term("电脑", 10)], vec![pair("电闹", "电脑", 2)]);
        assert_eq!(idx.apply_replacements("带电闹").0, "带电闹");
        // 用户选了「总是替换」
        let mut p = pair("电闹", "电脑", 1);
        p.confirmed = true;
        let idx = index(vec![term("电脑", 10)], vec![p]);
        assert_eq!(idx.apply_replacements("带电闹").0, "带电脑");
        // 错词是常用词：永远不直接替换
        let idx = index(vec![term("会话", 10)], vec![pair("绘画", "会话", 9)]);
        assert_eq!(idx.apply_replacements("这个绘画").0, "这个绘画");
        // 读音不唯一：词库里还有另一个同音词
        let idx = index(
            vec![term("电脑", 10), term("垫脑", 3)],
            vec![pair("电闹", "电脑", 5)],
        );
        assert_eq!(idx.apply_replacements("带电闹").0, "带电闹");
        // 错词是用户自己的词
        let idx = index(
            vec![term("电脑", 10), term("电闹", 1)],
            vec![pair("电闹", "电脑", 5)],
        );
        assert_eq!(idx.apply_replacements("带电闹").0, "带电闹");
        // 纯英文的错词不直接替换
        let idx = index(vec![], vec![pair("how work", "hardware", 9)]);
        assert_eq!(idx.apply_replacements("how work").0, "how work");
    }

    #[test]
    fn replacement_does_not_break_neighbouring_words() {
        let idx = index(vec![term("电脑", 10)], vec![pair("电闹", "电脑", 5)]);
        // 「闹钟」会被拆坏
        assert_eq!(idx.apply_replacements("买了个电闹钟").0, "买了个电闹钟");
        // 「带电」不受影响
        assert_eq!(idx.apply_replacements("记得带电闹").0, "记得带电脑");
    }

    #[test]
    fn hotwords_prefer_hard_and_recent_terms() {
        let now = 100 * 86_400_000i64;
        let mut a = term("pgvector", 3);
        a.last_used_at = Some(now);
        let mut b = term("时候", 50);
        b.last_used_at = Some(now);
        let mut c = term("向量库", 3);
        c.last_used_at = Some(now - 90 * 86_400_000);
        let d = term("画", 99);
        let idx = index(vec![a, b, c, d], vec![]);
        let hw = idx.hotwords(10, now, &[]);
        assert_eq!(hw[0], "pgvector");
        assert!(!hw.contains(&"画".to_string()));
        assert_eq!(idx.hotwords(1, now, &[]).len(), 1);
        assert!(!idx
            .hotwords(10, now, &["PGVector".into()])
            .contains(&"pgvector".to_string()));
    }

    #[test]
    fn tokenize_keeps_technical_words_whole() {
        let us = units("用 Node.js 和 GPT-4 写 C++");
        let words: Vec<String> = us
            .iter()
            .filter_map(|u| match u {
                Unit::Latin(w) => Some(w.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(words, vec!["node.js", "gpt-4", "c++"]);
    }
}
