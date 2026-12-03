//! 从用户的修改里学习（M2 工作包 2，设计见 docs/m2.md「工作包 2」）。
//!
//! 一条历史有三份文本：原文 R（规则层结果，含词库的直接替换）、输出 L（LLM 校正后，没走 LLM 时等于 R）、
//! 改后 U（用户改过的）。这里做三件事：
//!
//! 1. [`diff`]：把 L 和 U 对齐，抽出被改的片段，扩到整词，分类（同音 / 英文术语 / 措辞 / 标点……）。
//! 2. [`analyze`]：对值得学的片段，再看 R 在同一位置是什么，判断改的是哪一层（识别错了，还是 LLM 改错了），
//!    得出要做的更新（[`Action`]）。
//! 3. [`apply`]：把更新写进词库，按条记账；同一条历史再改一次时先撤回上次学到的（[`forget`]）。
//!
//! 纯 Rust、不依赖 Tauri，桌面端和评测（`eval/correction/learn.py`）走同一套代码。

use super::pinyin;
use super::store::{EventKind, Result, Store};
use super::{dict, Source};
use crate::text::is_cjk;

// ---------------------------------------------------------------------------
// 切单元
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Han,
    Latin,
    Punct,
}

#[derive(Debug, Clone)]
struct U<'a> {
    text: &'a str,
    kind: Kind,
    start: usize,
    end: usize,
}

/// 汉字一个字一个单元；英文词、数字串一个单元（`Node.js`、`GPT-4`、`C++` 不拆）；标点、符号各一个单元；
/// 空白不算单元（规则层会在中英文之间加空格，加上或删掉空格不算修改）。
fn split(text: &str) -> Vec<U<'_>> {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let word_char = |c: char| c.is_alphanumeric() && !is_cjk(c);
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let (pos, c) = chars[i];
        if is_cjk(c) {
            out.push(U {
                text: &text[pos..pos + c.len_utf8()],
                kind: Kind::Han,
                start: pos,
                end: pos + c.len_utf8(),
            });
            i += 1;
        } else if word_char(c) {
            let mut j = i + 1;
            while j < chars.len() {
                let c = chars[j].1;
                let next_word = chars.get(j + 1).is_some_and(|n| word_char(n.1));
                if word_char(c)
                    || (matches!(c, '.' | '-' | '\'' | '_') && next_word)
                    || matches!(c, '+' | '#')
                {
                    j += 1;
                } else {
                    break;
                }
            }
            let end = chars.get(j).map(|x| x.0).unwrap_or(text.len());
            out.push(U {
                text: &text[pos..end],
                kind: Kind::Latin,
                start: pos,
                end,
            });
            i = j;
        } else if c.is_whitespace() {
            i += 1;
        } else {
            out.push(U {
                text: &text[pos..pos + c.len_utf8()],
                kind: Kind::Punct,
                start: pos,
                end: pos + c.len_utf8(),
            });
            i += 1;
        }
    }
    out
}

// ---------------------------------------------------------------------------
// 对齐
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Op {
    /// before[i] == after[j]
    Eq(usize, usize),
    /// before[i] 被删
    Del(usize),
    /// after[j] 是新加的
    Ins(usize),
}

/// 太长的文本不对齐（O(n·m) 的表），当作整段重写。
const MAX_CELLS: usize = 4_000_000;

/// 最长公共子序列对齐。
fn align(a: &[U], b: &[U]) -> Option<Vec<Op>> {
    let (n, m) = (a.len(), b.len());
    if (n + 1) * (m + 1) > MAX_CELLS {
        return None;
    }
    let w = m + 1;
    let mut dp = vec![0u32; (n + 1) * w];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            dp[i * w + j] = if a[i].text == b[j].text {
                dp[(i + 1) * w + j + 1] + 1
            } else {
                dp[(i + 1) * w + j].max(dp[i * w + j + 1])
            };
        }
    }
    let mut ops = Vec::with_capacity(n.max(m));
    let (mut i, mut j) = (0, 0);
    while i < n && j < m {
        if a[i].text == b[j].text && dp[i * w + j] == dp[(i + 1) * w + j + 1] + 1 {
            ops.push(Op::Eq(i, j));
            i += 1;
            j += 1;
        } else if dp[(i + 1) * w + j] >= dp[i * w + j + 1] {
            ops.push(Op::Del(i));
            i += 1;
        } else {
            ops.push(Op::Ins(j));
            j += 1;
        }
    }
    ops.extend((i..n).map(Op::Del));
    ops.extend((j..m).map(Op::Ins));
    Some(ops)
}

/// 连续的非 `Eq` 操作，`[lo, hi)` 是 ops 里的下标。
/// 连续的内容修改。加删的标点不算修改、也把修改隔开：用户在改字的同时补了句号、逗号，
/// 「电闹 → 电脑。」学成的是「电闹 → 电脑」。
fn hunks(ops: &[Op], bu: &[U], au: &[U]) -> Vec<(usize, usize)> {
    let content = |o: &Op| match *o {
        Op::Eq(..) => false,
        Op::Del(i) => bu[i].kind != Kind::Punct,
        Op::Ins(j) => au[j].kind != Kind::Punct,
    };
    let mut out = Vec::new();
    let mut k = 0;
    while k < ops.len() {
        if !content(&ops[k]) {
            k += 1;
            continue;
        }
        let lo = k;
        while k < ops.len() && content(&ops[k]) {
            k += 1;
        }
        out.push((lo, k));
    }
    out
}

fn before_idx(op: Op) -> Option<usize> {
    match op {
        Op::Eq(i, _) | Op::Del(i) => Some(i),
        Op::Ins(_) => None,
    }
}

fn after_idx(op: Op) -> Option<usize> {
    match op {
        Op::Eq(_, j) | Op::Ins(j) => Some(j),
        Op::Del(_) => None,
    }
}

// ---------------------------------------------------------------------------
// 分类
// ---------------------------------------------------------------------------

/// 一处修改是哪一类。只有 [`EditKind::learnable`] 的会变成改正对。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditKind {
    /// 只改了标点或空白
    Punctuation,
    /// 加了内容
    Insert,
    /// 删了内容
    Delete,
    /// 同音字（无声调拼音相同，多音字有一个读音对上就算）
    Homophone,
    /// 只有一个字是近音（z/zh 之类，见工作包 1）
    NearHomophone,
    /// 英文术语：音译成了汉字（卡夫卡 → Kafka）或拼错的英文（cafca → Kafka）
    Term,
    /// 英文只改了大小写（github → GitHub）
    Case,
    /// 换了说法（会议 → 讨论、八个 → 8 个），或者读音对不上
    Wording,
}

impl EditKind {
    pub fn learnable(self) -> bool {
        matches!(self, Self::Homophone | Self::NearHomophone | Self::Term)
    }

    pub fn code(self) -> &'static str {
        match self {
            Self::Punctuation => "punctuation",
            Self::Insert => "insert",
            Self::Delete => "delete",
            Self::Homophone => "homophone",
            Self::NearHomophone => "near_homophone",
            Self::Term => "term",
            Self::Case => "case",
            Self::Wording => "wording",
        }
    }
}

/// 一处修改最长多长，超过就算措辞（不是识别错一个词）。
const MAX_HAN: usize = 8;
const MAX_LATIN: usize = 4;

fn count(units: &[&U], kind: Kind) -> usize {
    units.iter().filter(|u| u.kind == kind).count()
}

/// 读音字母串：汉字取第一个读音的拼音，英文小写，连在一起（「太瑞」→ tairui，「get hub」→ gethub）。
fn phonetic(units: &[&U]) -> String {
    let mut s = String::new();
    for u in units {
        match u.kind {
            Kind::Han => {
                let c = u.text.chars().next().unwrap_or(' ');
                match pinyin::readings(c).first() {
                    Some(r) => s.push_str(r.base),
                    None => s.push(c),
                }
            }
            Kind::Latin => s.extend(u.text.chars().flat_map(char::to_lowercase)),
            Kind::Punct => {}
        }
    }
    s
}

fn levenshtein(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    let mut cur = vec![0; b.len() + 1];
    for i in 1..=a.len() {
        cur[0] = i;
        for j in 1..=b.len() {
            let sub = prev[j - 1] + usize::from(a[i - 1] != b[j - 1]);
            cur[j] = sub.min(prev[j] + 1).min(cur[j - 1] + 1);
        }
        std::mem::swap(&mut prev, &mut cur);
    }
    prev[b.len()]
}

/// 两个字的读音关系：`Some(false)` 同音，`Some(true)` 近音，`None` 都不是。
fn han_sound(a: char, b: char) -> Option<bool> {
    let (ra, rb) = (pinyin::readings(a), pinyin::readings(b));
    if ra.iter().any(|x| rb.iter().any(|y| x.base == y.base)) {
        return Some(false);
    }
    let near = ra.iter().any(|x| {
        let f = pinyin::fuzzy(x.base);
        rb.iter().any(|y| pinyin::fuzzy(y.base) == f)
    });
    near.then_some(true)
}

fn classify(before: &[&U], after: &[&U]) -> EditKind {
    let content = |us: &[&U]| -> Vec<String> {
        us.iter()
            .filter(|u| u.kind != Kind::Punct)
            .map(|u| u.text.to_string())
            .collect()
    };
    let (b, a) = (content(before), content(after));
    if b == a {
        return EditKind::Punctuation;
    }
    if b.is_empty() {
        return EditKind::Insert;
    }
    if a.is_empty() {
        return EditKind::Delete;
    }
    let (bh, bl) = (count(before, Kind::Han), count(before, Kind::Latin));
    let (ah, al) = (count(after, Kind::Han), count(after, Kind::Latin));
    if bh > MAX_HAN || ah > MAX_HAN || bl > MAX_LATIN || al > MAX_LATIN {
        return EditKind::Wording;
    }
    // 只差大小写
    if bh == 0 && ah == 0 && b.concat().to_lowercase() == a.concat().to_lowercase() {
        return EditKind::Case;
    }
    // 同音 / 近音：两边都是汉字、一样长，逐字比
    if bl == 0 && al == 0 && bh == ah {
        let bc: Vec<char> = b.concat().chars().collect();
        let ac: Vec<char> = a.concat().chars().collect();
        let mut near = 0;
        let mut differs = false;
        for (x, y) in bc.iter().zip(&ac) {
            if x == y {
                continue;
            }
            differs = true;
            match han_sound(*x, *y) {
                Some(false) => {}
                Some(true) => near += 1,
                None => return EditKind::Wording,
            }
        }
        return match (differs, near) {
            (false, _) => EditKind::Punctuation,
            (true, 0) => EditKind::Homophone,
            (true, 1) => EditKind::NearHomophone,
            _ => EditKind::Wording,
        };
    }
    // 英文术语：有一边是英文，两边的读音字母串差得不多
    if bl > 0 || al > 0 {
        let (pb, pa) = (phonetic(before), phonetic(after));
        let longer = pb.chars().count().max(pa.chars().count());
        if !pb.is_empty() && !pa.is_empty() && levenshtein(&pb, &pa) * 2 <= longer {
            return EditKind::Term;
        }
    }
    EditKind::Wording
}

// ---------------------------------------------------------------------------
// diff：抽出被改的片段
// ---------------------------------------------------------------------------

/// 整体上是哪种修改。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// 没改
    Unchanged,
    /// 只改了标点或空白
    PunctuationOnly,
    /// 整段重写或增删了大段内容：什么都不学
    Rewrite,
    /// 有具体的几处修改
    Edited,
}

impl Outcome {
    pub fn code(self) -> &'static str {
        match self {
            Self::Unchanged => "unchanged",
            Self::PunctuationOnly => "punctuation_only",
            Self::Rewrite => "rewrite",
            Self::Edited => "edited",
        }
    }
}

/// 一处修改。`before` / `after` 是两边原文里的片段（扩到整词之后），`*_span` 是字节范围。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edit {
    pub before: String,
    pub after: String,
    pub kind: EditKind,
    pub before_span: (usize, usize),
    pub after_span: (usize, usize),
    /// before 一边的单元下标范围（内部用：映射到原文 R）
    units: (usize, usize),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diff {
    pub outcome: Outcome,
    pub edits: Vec<Edit>,
}

/// 改动块超过几个就算重写。
const MAX_HUNKS: usize = 4;

/// U 的分词（jieba，只用词典、不猜新词：HMM 会把「会话存」猜成一个词），每个词的字节范围。
fn word_spans(text: &str) -> Vec<(usize, usize)> {
    let mut at = 0;
    dict::get()
        .jieba()
        .cut(text, false)
        .into_iter()
        .map(|w| {
            let s = (at, at + w.word.len());
            at = s.1;
            s
        })
        .collect()
}

/// 把 `before` 改成 `after` 改了哪些地方。
pub fn diff(before: &str, after: &str) -> Diff {
    let (bu, au) = (split(before), split(after));
    let content = |us: &[U]| us.iter().filter(|u| u.kind != Kind::Punct).count();
    let Some(ops) = align(&bu, &au) else {
        return Diff {
            outcome: Outcome::Rewrite,
            edits: Vec::new(),
        };
    };
    let raw = hunks(&ops, &bu, &au);
    if raw.is_empty() {
        let outcome = if before == after {
            Outcome::Unchanged
        } else {
            Outcome::PunctuationOnly
        };
        return Diff {
            outcome,
            edits: Vec::new(),
        };
    }
    // 改了多少内容（不算标点），按扩成整词之前算
    let mut changed = 0;
    let mut content_hunks = 0;
    for &(lo, hi) in &raw {
        let del = ops[lo..hi]
            .iter()
            .filter_map(|o| before_idx(*o))
            .filter(|&i| bu[i].kind != Kind::Punct)
            .count();
        let ins = ops[lo..hi]
            .iter()
            .filter_map(|o| after_idx(*o))
            .filter(|&j| au[j].kind != Kind::Punct)
            .count();
        changed += del.max(ins);
        if del + ins > 0 {
            content_hunks += 1;
        }
    }
    if changed == 0 {
        return Diff {
            outcome: Outcome::PunctuationOnly,
            edits: Vec::new(),
        };
    }
    let total = content(&bu).max(content(&au));
    if changed * 2 > total || content_hunks > MAX_HUNKS {
        return Diff {
            outcome: Outcome::Rewrite,
            edits: Vec::new(),
        };
    }

    // 扩到整词：U 里覆盖这一块的 jieba 词，两边一起扩（扩进来的单元两边一样）
    let words = word_spans(after);
    let mut spans: Vec<(usize, usize)> = Vec::new();
    for &(lo0, hi0) in &raw {
        let (mut lo, mut hi) = (lo0, hi0);
        let ins: Vec<usize> = ops[lo..hi].iter().filter_map(|o| after_idx(*o)).collect();
        let dels = ops[lo..hi].iter().any(|o| matches!(o, Op::Del(_)));
        if let (Some(&first), Some(&last)) = (ins.first(), ins.last()) {
            let (s, e) = (au[first].start, au[last].end);
            let ws = words
                .iter()
                .filter(|w| w.1 > s && w.0 < e)
                .map(|w| w.0)
                .min()
                .unwrap_or(s);
            let we = words
                .iter()
                .filter(|w| w.1 > s && w.0 < e)
                .map(|w| w.1)
                .max()
                .unwrap_or(e);
            while lo > 0 {
                match ops[lo - 1] {
                    Op::Eq(_, j) if au[j].start >= ws => lo -= 1,
                    _ => break,
                }
            }
            while hi < ops.len() {
                match ops[hi] {
                    Op::Eq(_, j) if au[j].end <= we => hi += 1,
                    _ => break,
                }
            }
            // 换掉的是汉字、扩完 U 一边还只有一个汉字：再带上一个相邻的汉字（词库不匹配单字）
            let han_after = ops[lo..hi]
                .iter()
                .filter_map(|o| after_idx(*o))
                .filter(|&j| au[j].kind != Kind::Punct)
                .collect::<Vec<_>>();
            if dels && han_after.len() == 1 && au[han_after[0]].kind == Kind::Han {
                let ch = au[han_after[0]].text;
                // 和左右哪个字更像一个词：词典词频，其次是不是词典里某个词的一部分（「会话」不在裁过的
                // 词典里，但有「会话式」）
                let score = |k: usize, left: bool| -> Option<(u32, bool)> {
                    let Op::Eq(_, j) = ops[k] else { return None };
                    if au[j].kind != Kind::Han {
                        return None;
                    }
                    let w = if left {
                        format!("{}{ch}", au[j].text)
                    } else {
                        format!("{ch}{}", au[j].text)
                    };
                    let d = dict::get();
                    Some((d.freq(&w), d.inside_longer_word(&w)))
                };
                let l = (lo > 0).then(|| score(lo - 1, true)).flatten();
                let r = (hi < ops.len()).then(|| score(hi, false)).flatten();
                match (l, r) {
                    (Some(a), Some(b)) if a >= b => lo -= 1,
                    (Some(_), None) => lo -= 1,
                    (_, Some(_)) => hi += 1,
                    _ => {}
                }
            }
        }
        match spans.last_mut() {
            Some(prev) if lo <= prev.1 => prev.1 = prev.1.max(hi),
            _ => spans.push((lo, hi)),
        }
    }

    let mut edits = Vec::new();
    for (lo, hi) in spans {
        let bi: Vec<usize> = ops[lo..hi].iter().filter_map(|o| before_idx(*o)).collect();
        let ai: Vec<usize> = ops[lo..hi].iter().filter_map(|o| after_idx(*o)).collect();
        let b_units: Vec<&U> = bi.iter().map(|&i| &bu[i]).collect();
        let a_units: Vec<&U> = ai.iter().map(|&j| &au[j]).collect();
        let kind = classify(&b_units, &a_units);
        let span = |us: &[&U], text: &str, fallback: usize| -> ((usize, usize), String) {
            match (us.first(), us.last()) {
                (Some(f), Some(l)) => ((f.start, l.end), text[f.start..l.end].to_string()),
                _ => ((fallback, fallback), String::new()),
            }
        };
        // 空的一边：位置取相邻的单元
        let b_at = ops[..lo]
            .iter()
            .rev()
            .find_map(|o| before_idx(*o))
            .map(|i| bu[i].end)
            .unwrap_or(0);
        let a_at = ops[..lo]
            .iter()
            .rev()
            .find_map(|o| after_idx(*o))
            .map(|j| au[j].end)
            .unwrap_or(0);
        let (before_span, before_text) = span(&b_units, before, b_at);
        let (after_span, after_text) = span(&a_units, after, a_at);
        let units = match (bi.first(), bi.last()) {
            (Some(&f), Some(&l)) => (f, l + 1),
            _ => (0, 0),
        };
        edits.push(Edit {
            before: before_text,
            after: after_text,
            kind,
            before_span,
            after_span,
            units,
        });
    }
    Diff {
        outcome: Outcome::Edited,
        edits,
    }
}

// ---------------------------------------------------------------------------
// analyze：哪一层错了、要做什么
// ---------------------------------------------------------------------------

/// 改正改的是哪一层。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Layer {
    /// 识别（或规则层的直接替换）错了，LLM 没动这里
    Asr,
    /// 识别是对的，LLM 把它改错了
    Llm,
    /// 识别错了，LLM 也改了但没改对；`asr` 是识别结果在这里的写法
    Both { asr: String },
}

/// 要对词库做的更新。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// 用户把 `wrong` 改成了 `right`：改正对 +1。如果已经有反方向的改正对（`right → wrong`，
    /// 系统把对的换错了），改为否定那一对，不学这一对。
    Correct {
        wrong: String,
        right: String,
        context: String,
    },
    /// 系统把 `wrong` 换成 `right` 换错了：改正对 `wrong → right` 被否定 +1。
    /// `create`：没有这个改正对时建一个只有否定的，用来压住同一对的同音候选。
    Reject {
        wrong: String,
        right: String,
        create: bool,
        context: String,
    },
    /// 用户真的在用这个词：进词库、使用次数 +1。
    Use { term: String },
}

/// 一处值得学的修改。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lesson {
    pub edit: Edit,
    pub layer: Layer,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Analysis {
    pub outcome: Outcome,
    /// L → U 的全部修改（包括不学的）
    pub edits: Vec<Edit>,
    /// 其中值得学的，和它们改的是哪一层
    pub lessons: Vec<Lesson>,
    pub actions: Vec<Action>,
}

/// 上下文样例最长多少字（超过时取修改处前后各一段）。
const CONTEXT_CHARS: usize = 40;

fn context_of(text: &str, span: (usize, usize)) -> String {
    let n = text.chars().count();
    if n <= CONTEXT_CHARS {
        return text.trim().to_string();
    }
    let start_ch = text[..span.0].chars().count();
    let len_ch = text[span.0..span.1].chars().count();
    let pad = CONTEXT_CHARS.saturating_sub(len_ch) / 2;
    let from = start_ch.saturating_sub(pad);
    let to = (start_ch + len_ch + pad).min(n);
    let s: String = text.chars().skip(from).take(to - from).collect();
    s.trim().to_string()
}

/// 只算两个汉字以上、或带英文的词（单字不进词库）。
fn term_like(s: &str) -> bool {
    let us = split(s);
    count(&us.iter().collect::<Vec<_>>(), Kind::Han) >= 2
        || us
            .iter()
            .any(|u| u.kind == Kind::Latin && u.text.len() >= 2)
}

fn content_key(s: &str) -> String {
    split(s)
        .into_iter()
        .filter(|u| u.kind != Kind::Punct)
        .map(|u| u.text)
        .collect()
}

/// 两段文字的内容（不算标点和空白）差了几个单元（删的加加的）。
/// （差了几个单元，对齐，`a` 的内容单元的字节位置）
type Distance = (usize, Vec<Op>, Vec<(usize, usize)>);

fn content_distance(a: &str, b: &str) -> Option<Distance> {
    let au: Vec<U> = split(a)
        .into_iter()
        .filter(|u| u.kind != Kind::Punct)
        .collect();
    let bu: Vec<U> = split(b)
        .into_iter()
        .filter(|u| u.kind != Kind::Punct)
        .collect();
    let ops = align(&au, &bu)?;
    let n = ops.iter().filter(|o| !matches!(o, Op::Eq(..))).count();
    Some((n, ops, au.iter().map(|u| (u.start, u.end)).collect()))
}

/// 用户把系统换进去的词换回去了：L 里某处 `right` 换回 `wrong` 后，和 U 的差别变小、换回的词和 U 完全对上。
/// 不看标点（「来不及的」改成「来，不急的」也算换回）。返回换回后的 L 和那一处的位置。
fn find_revert(
    output: &str,
    user: &str,
    known: &[(String, String)],
) -> Option<(usize, usize, String)> {
    let (base, _, _) = content_distance(output, user)?;
    if base == 0 {
        return None;
    }
    for (k, (wrong, right)) in known.iter().enumerate() {
        if right.is_empty() || wrong == right {
            continue;
        }
        for (p, _) in output.match_indices(right.as_str()) {
            let cand = format!("{}{wrong}{}", &output[..p], &output[p + right.len()..]);
            let Some((n, ops, pos)) = content_distance(&cand, user) else {
                continue;
            };
            let span = (p, p + wrong.len());
            // 换回的词的每个单元都和 U 对上
            let inside = |i: usize| pos[i].0 >= span.0 && pos[i].1 <= span.1;
            let all_eq = !ops.iter().any(|o| matches!(*o, Op::Del(i) if inside(i)));
            if n < base && all_eq {
                return Some((k, p, cand));
            }
        }
    }
    None
}

/// `rules`：原文 R；`output`：输出 L（没走 LLM 时等于 R）；`user`：用户改后的 U。
pub fn analyze(rules: &str, output: &str, user: &str) -> Analysis {
    analyze_with(rules, output, user, &[])
}

/// 和 [`analyze`] 一样，另外认出「把系统换进去的词换回去」：`known` 是词库里在用的改正对（错词，对词）。
/// 换回的直接记成否定，不管用户同时加了什么标点、词的边界怎么切。
pub fn analyze_with(rules: &str, output: &str, user: &str, known: &[(String, String)]) -> Analysis {
    let mut actions = Vec::new();
    let (mut rules, mut output) = (rules.to_string(), output.to_string());
    for _ in 0..8 {
        let Some((k, p, cand)) = find_revert(&output, user, known) else {
            break;
        };
        let (wrong, right) = &known[k];
        actions.push(Action::Reject {
            wrong: wrong.clone(),
            right: right.clone(),
            create: false,
            context: context_of(&cand, (p, p + wrong.len())),
        });
        // R 里同一处也是这个词（识别出来的、或规则层直接换的）：一起换回，后面不再当成识别错误
        let nth = output[..p].matches(right.as_str()).count();
        if rules.matches(right.as_str()).count() == output.matches(right.as_str()).count() {
            if let Some((rp, _)) = rules.match_indices(right.as_str()).nth(nth) {
                rules = format!("{}{wrong}{}", &rules[..rp], &rules[rp + right.len()..]);
            }
        }
        output = cand;
    }
    let (rules, output) = (rules.as_str(), output.as_str());
    let d = diff(output, user);
    let mut lessons = Vec::new();
    if d.outcome != Outcome::Edited {
        let outcome = if actions.is_empty() {
            d.outcome
        } else {
            Outcome::Edited
        };
        return Analysis {
            outcome,
            edits: d.edits,
            lessons,
            actions,
        };
    }
    // R 和 L 也对齐一次，把 L 里的位置映射到 R
    let (ru, lu) = (split(rules), split(output));
    let rl = if rules == output {
        None
    } else {
        align(&ru, &lu)
    };
    for e in &d.edits {
        if e.kind == EditKind::Case && term_like(&e.after) {
            actions.push(Action::Use {
                term: e.after.clone(),
            });
        }
        if !e.kind.learnable() {
            continue;
        }
        let asr_text = match &rl {
            None => e.before.clone(),
            Some(ops) => map_to_rules(ops, &ru, rules, e.units).unwrap_or_default(),
        };
        let context = context_of(user, e.after_span);
        let (x, y, z) = (
            content_key(&e.before),
            content_key(&e.after),
            content_key(&asr_text),
        );
        let layer = if z == x {
            Layer::Asr
        } else if z == y {
            Layer::Llm
        } else {
            Layer::Both {
                asr: asr_text.clone(),
            }
        };
        match &layer {
            Layer::Asr => actions.push(Action::Correct {
                wrong: e.before.clone(),
                right: e.after.clone(),
                context,
            }),
            Layer::Llm => {
                actions.push(Action::Reject {
                    wrong: e.after.clone(),
                    right: e.before.clone(),
                    create: true,
                    context,
                });
                if term_like(&e.after) {
                    actions.push(Action::Use {
                        term: e.after.clone(),
                    });
                }
            }
            Layer::Both { asr } => {
                // 识别的写法到对的写法也得是同音或术语，才学
                let za: Vec<U> = split(asr);
                let ya: Vec<U> = split(&e.after);
                let k = classify(
                    &za.iter().collect::<Vec<_>>(),
                    &ya.iter().collect::<Vec<_>>(),
                );
                if k.learnable() {
                    actions.push(Action::Correct {
                        wrong: asr.clone(),
                        right: e.after.clone(),
                        context: context.clone(),
                    });
                }
                actions.push(Action::Reject {
                    wrong: asr.clone(),
                    right: e.before.clone(),
                    create: false,
                    context,
                });
            }
        }
        lessons.push(Lesson {
            edit: e.clone(),
            layer,
        });
    }
    Analysis {
        outcome: d.outcome,
        edits: d.edits,
        lessons,
        actions,
    }
}

/// L 的单元 `[lo, hi)` 在 R 里对应的文本（R → L 的对齐 `ops`）。对不上时为 `None`。
fn map_to_rules(ops: &[Op], ru: &[U], rules: &str, (lo, hi): (usize, usize)) -> Option<String> {
    if lo >= hi {
        return None;
    }
    let mut first = ops
        .iter()
        .position(|o| matches!(after_idx(*o), Some(j) if j >= lo))?;
    let mut last = ops
        .iter()
        .rposition(|o| matches!(after_idx(*o), Some(j) if j < hi))?;
    if last < first {
        return None;
    }
    // 紧挨着的、只在 R 里有的单元也算（R「会画」→ L「绘画」对齐成：删「会」、加「绘」、「画」相同）
    while first > 0 && matches!(ops[first - 1], Op::Del(_)) {
        first -= 1;
    }
    while last + 1 < ops.len() && matches!(ops[last + 1], Op::Del(_)) {
        last += 1;
    }
    let r: Vec<usize> = ops[first..=last]
        .iter()
        .filter_map(|o| before_idx(*o))
        .collect();
    match (r.first(), r.last()) {
        (Some(&a), Some(&b)) => Some(rules[ru[a].start..ru[b].end].to_string()),
        _ => Some(String::new()),
    }
}

// ---------------------------------------------------------------------------
// apply：写进词库
// ---------------------------------------------------------------------------

/// 这次学到了什么（给日志和界面看）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Report {
    /// 改正对 +1 的（错词，对词）
    pub learned: Vec<(String, String)>,
    /// 被否定 +1 的（错词，对词）
    pub rejected: Vec<(String, String)>,
}

fn ignore_invalid<T>(r: Result<T>) -> Result<Option<T>> {
    match r {
        Ok(v) => Ok(Some(v)),
        Err(super::store::Error::Invalid(_)) => Ok(None),
        Err(e) => Err(e),
    }
}

fn reject(
    store: &Store,
    entry: &str,
    id: &str,
    context: &str,
    report: &mut Report,
    pair: (&str, &str),
) -> Result<()> {
    store.bump_pair(id, 0, 1)?;
    store.record_event(entry, EventKind::Reject, id)?;
    if let Some(ex) = store.add_example(id, Some(context), true)? {
        store.record_event(entry, EventKind::Example, &ex)?;
    }
    report
        .rejected
        .push((pair.0.to_string(), pair.1.to_string()));
    Ok(())
}

fn use_term(store: &Store, entry: &str, term: &str) -> Result<()> {
    let id = match store.term_id(term)? {
        Some(id) => Some(id),
        None => ignore_invalid(store.add_term(term, Source::Correction))?.flatten(),
    };
    if let Some(id) = id {
        store.bump_usage(std::slice::from_ref(&id), super::now_ms())?;
        store.record_event(entry, EventKind::Use, &id)?;
    }
    Ok(())
}

/// 把一条历史（`entry`，桌面端是录音文件名）的修改写进词库。这条以前学过的先撤回，再按这次的重新学，
/// 所以同一条改几次不会重复计数。
/// 词库里在用的改正对（错词，对词），给 [`analyze_with`] 认「换回去」用。
pub fn known_pairs(store: &Store) -> Result<Vec<(String, String)>> {
    Ok(store
        .list_pairs()?
        .into_iter()
        .filter(|p| p.count > 0 && !p.disabled)
        .map(|p| (p.wrong, p.right))
        .collect())
}

/// [`analyze_with`]，改正对从词库里取。
pub fn analyze_in(store: &Store, rules: &str, output: &str, user: &str) -> Result<Analysis> {
    Ok(analyze_with(rules, output, user, &known_pairs(store)?))
}

pub fn apply(store: &Store, entry: &str, analysis: &Analysis) -> Result<Report> {
    store.transaction(|store| {
        forget_in(store, entry)?;
        let mut report = Report::default();
        for action in &analysis.actions {
            match action {
                Action::Correct {
                    wrong,
                    right,
                    context,
                } => {
                    // 系统有反方向的改正对：是它把对的换错了，用户改回来
                    if let Some(rev) = store.pair_state(right, wrong)? {
                        if !rev.deleted && rev.count > 0 {
                            reject(store, entry, &rev.id, context, &mut report, (right, wrong))?;
                            continue;
                        }
                    }
                    let Some(Some(id)) = ignore_invalid(store.learned_pair(wrong, right, true))?
                    else {
                        continue;
                    };
                    store.bump_pair(&id, 1, 0)?;
                    store.record_event(entry, EventKind::Confirm, &id)?;
                    if let Some(ex) = store.add_example(&id, Some(context), false)? {
                        store.record_event(entry, EventKind::Example, &ex)?;
                    }
                    use_term(store, entry, right)?;
                    report.learned.push((wrong.clone(), right.clone()));
                }
                Action::Reject {
                    wrong,
                    right,
                    create,
                    context,
                } => {
                    let id = match store.pair_state(wrong, right)? {
                        Some(p) if p.deleted => None,
                        Some(p) => Some(p.id),
                        None if *create => {
                            ignore_invalid(store.learned_pair(wrong, right, false))?.flatten()
                        }
                        None => None,
                    };
                    if let Some(id) = id {
                        reject(store, entry, &id, context, &mut report, (wrong, right))?;
                    }
                }
                Action::Use { term } => use_term(store, entry, term)?,
            }
        }
        Ok(report)
    })
}

fn forget_in(store: &Store, entry: &str) -> Result<()> {
    for (kind, target) in store.take_events(entry)? {
        match kind {
            EventKind::Confirm => store.bump_pair(&target, -1, 0)?,
            EventKind::Reject => store.bump_pair(&target, 0, -1)?,
            EventKind::Use => store.unbump_usage(&target)?,
            EventKind::Example => store.delete_example(&target)?,
        }
    }
    Ok(())
}

/// 撤回从这条历史学到的一切（用户「恢复」了这条、删掉了改后的版本）。
pub fn forget(store: &Store, entry: &str) -> Result<()> {
    store.transaction(|store| forget_in(store, entry))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexicon::{LexiconIndex, PairSource};

    fn one(before: &str, after: &str) -> (String, String, EditKind) {
        let d = diff(before, after);
        assert_eq!(d.outcome, Outcome::Edited, "{before} → {after}: {d:?}");
        assert_eq!(d.edits.len(), 1, "{before} → {after}: {:?}", d.edits);
        let e = &d.edits[0];
        (e.before.clone(), e.after.clone(), e.kind)
    }

    fn pair(w: &str, r: &str, k: EditKind) -> (String, String, EditKind) {
        (w.to_string(), r.to_string(), k)
    }

    #[test]
    fn chinese_homophones_expand_to_whole_words() {
        assert_eq!(
            one("把这个会画存一下", "把这个会话存一下"),
            pair("会画", "会话", EditKind::Homophone)
        );
        assert_eq!(
            one("推力的时候显存不够。", "推理的时候显存不够。"),
            pair("推力", "推理", EditKind::Homophone)
        );
        assert_eq!(
            one("用向量数句库存一下", "用向量数据库存一下"),
            pair("数句库", "数据库", EditKind::Homophone)
        );
        // 近音：一个字 s/sh
        assert_eq!(
            one("这个页面的加载素度太慢了", "这个页面的加载速度太慢了").2,
            EditKind::Homophone
        );
        assert_eq!(
            one("我们资持这个方案", "我们支持这个方案"),
            pair("资持", "支持", EditKind::NearHomophone)
        );
    }

    #[test]
    fn a_single_changed_character_takes_a_neighbour() {
        let (b, a, k) = one("我在来一次", "我再来一次");
        assert_eq!(k, EditKind::Homophone);
        assert_eq!(b.chars().count(), 2, "{b}");
        assert!(a.contains('再'));
    }

    #[test]
    fn english_terms_and_spelling() {
        assert_eq!(
            one("我把代码推到get hub上了", "我把代码推到 GitHub 上了"),
            pair("get hub", "GitHub", EditKind::Term)
        );
        assert_eq!(
            one("用卡夫卡做消息队列", "用 Kafka 做消息队列"),
            pair("卡夫卡", "Kafka", EditKind::Term)
        );
        assert_eq!(
            one("用 cafca 做消息队列", "用 Kafka 做消息队列"),
            pair("cafca", "Kafka", EditKind::Term)
        );
        assert_eq!(
            one("这个项目用的是太瑞框架", "这个项目用的是 Tauri 框架"),
            pair("太瑞", "Tauri", EditKind::Term)
        );
        assert_eq!(
            one(
                "push it to github now please",
                "push it to GitHub now please"
            ),
            pair("github", "GitHub", EditKind::Case)
        );
        // 纯英文句子里拼错的词
        assert_eq!(
            one("we use cubernetes in prod", "we use Kubernetes in prod").2,
            EditKind::Term
        );
    }

    #[test]
    fn wording_is_not_a_correction() {
        assert_eq!(
            one("明天的会议改到下午", "明天的讨论改到下午").2,
            EditKind::Wording
        );
        // 中文换成意思相同的英文：读音对不上
        assert_eq!(
            one("明天的会议改到下午", "明天的 meeting 改到下午").2,
            EditKind::Wording
        );
        assert_eq!(
            one("这个占了八个G内存", "这个占了8个G内存").2,
            EditKind::Wording
        );
    }

    #[test]
    fn mixed_sentences_and_several_edits() {
        let d = diff(
            "那台GPU夫务器又挂了，先把服务不输到预发环境",
            "那台 GPU 服务器又挂了，先把服务部署到预发环境",
        );
        assert_eq!(d.outcome, Outcome::Edited);
        let got: Vec<_> = d
            .edits
            .iter()
            .map(|e| (e.before.as_str(), e.after.as_str(), e.kind))
            .collect();
        assert_eq!(
            got,
            vec![
                ("夫务器", "服务器", EditKind::Homophone),
                ("不输", "部署", EditKind::Homophone),
            ]
        );
    }

    #[test]
    fn punctuation_spaces_and_case_only() {
        assert_eq!(diff("你好，世界", "你好，世界").outcome, Outcome::Unchanged);
        assert_eq!(
            diff("你好世界", "你好，世界。").outcome,
            Outcome::PunctuationOnly
        );
        assert_eq!(
            diff("跑一下unit test", "跑一下 unit test").outcome,
            Outcome::PunctuationOnly
        );
    }

    #[test]
    fn rewrites_and_inserted_content_are_not_learned() {
        assert_eq!(
            diff(
                "今天下午把新版本部署到测试环境",
                "算了，这个先不发，明天再说吧"
            )
            .outcome,
            Outcome::Rewrite
        );
        // 加了一段内容：是插入，不是改正
        let d = diff("明天开会", "明天下午三点在大会议室开会");
        assert!(
            d.outcome == Outcome::Rewrite || d.edits.iter().all(|e| !e.kind.learnable()),
            "{d:?}"
        );
        let d = diff("这个接口的文档更新了吗我等会儿看", "这个接口的文档更新了吗");
        assert!(d.edits.iter().all(|e| e.kind == EditKind::Delete), "{d:?}");
        assert!(analyze(
            "a",
            "这个接口的文档更新了吗我等会儿看",
            "这个接口的文档更新了吗"
        )
        .actions
        .is_empty());
    }

    #[test]
    fn which_layer_was_wrong() {
        // 识别错了，LLM 没动
        let a = analyze("新建一个绘画", "新建一个绘画。", "新建一个会话。");
        assert_eq!(a.lessons[0].layer, Layer::Asr);
        assert!(
            matches!(&a.actions[0], Action::Correct { wrong, right, .. } if wrong == "绘画" && right == "会话")
        );
        // LLM 把对的改错了（台风「登陆」被改成「登录」）
        let a = analyze(
            "台风预计今晚在广东登陆",
            "台风预计今晚在广东登录。",
            "台风预计今晚在广东登陆。",
        );
        assert_eq!(a.lessons[0].layer, Layer::Llm);
        assert!(
            matches!(&a.actions[0], Action::Reject { wrong, right, create: true, .. } if wrong == "登陆" && right == "登录")
        );
        // 识别错了，LLM 改了但没改对
        let a = analyze("这个会画太长了", "这个绘画太长了。", "这个会话太长了。");
        assert_eq!(
            a.lessons[0].layer,
            Layer::Both {
                asr: "会画".into()
            }
        );
        assert!(
            matches!(&a.actions[0], Action::Correct { wrong, right, .. } if wrong == "会画" && right == "会话")
        );
        assert!(
            matches!(&a.actions[1], Action::Reject { wrong, right, create: false, .. } if wrong == "会画" && right == "绘画")
        );
    }

    #[test]
    fn learning_counts_and_forgetting() {
        let s = Store::open_in_memory().unwrap();
        let a = analyze(
            "明天记得带电闹去公司",
            "明天记得带电闹去公司。",
            "明天记得带电脑去公司。",
        );
        apply(&s, "e1", &a).unwrap();
        // 同一条再改一次：不重复计数
        apply(&s, "e1", &a).unwrap();
        let p = &s.list_pairs().unwrap()[0];
        assert_eq!(
            (p.wrong.as_str(), p.right.as_str(), p.count),
            ("电闹", "电脑", 1)
        );
        assert_eq!(p.source, PairSource::Learned);
        assert_eq!(p.examples, vec!["明天记得带电脑去公司。"]);
        // 词库里有了对词
        assert!(s.term_id("电脑").unwrap().is_some());
        apply(&s, "e2", &a).unwrap();
        apply(&s, "e3", &a).unwrap();
        assert_eq!(s.list_pairs().unwrap()[0].count, 3);
        // 三次之后直接替换
        let idx = LexiconIndex::build(&s.snapshot().unwrap());
        assert_eq!(idx.apply_replacements("带电闹去开会").0, "带电脑去开会");
        // 撤回一条
        forget(&s, "e3").unwrap();
        assert_eq!(s.list_pairs().unwrap()[0].count, 2);
        forget(&s, "e1").unwrap();
        forget(&s, "e2").unwrap();
        // 全撤回了：等于没学过，不列出
        assert!(s.list_pairs().unwrap().is_empty());
    }

    #[test]
    fn reverting_a_replacement_rejects_the_pair() {
        let s = Store::open_in_memory().unwrap();
        s.add_pair("登陆", "登录", PairSource::Manual, false, 3, None)
            .unwrap();
        // 规则层直接替换了（R 已经是「登录」），用户改回「登陆」：不学「登录 → 登陆」，否定「登陆 → 登录」
        let a = analyze("台风在广东登录", "台风在广东登录。", "台风在广东登陆。");
        let r = apply(&s, "e1", &a).unwrap();
        assert!(r.learned.is_empty());
        assert_eq!(r.rejected, vec![("登陆".into(), "登录".into())]);
        let p = &s.list_pairs().unwrap()[0];
        assert_eq!((p.count, p.rejected), (3, 1));
        assert_eq!(p.counter_examples, vec!["台风在广东登陆。"]);
        assert!(s.pair_state("登录", "登陆").unwrap().is_none());
    }

    #[test]
    fn deleted_learned_pairs_stay_deleted() {
        let s = Store::open_in_memory().unwrap();
        let a = analyze("带电闹", "带电闹", "带电脑");
        apply(&s, "e1", &a).unwrap();
        let id = s.list_pairs().unwrap()[0].id.clone();
        s.delete_pair(&id).unwrap();
        apply(&s, "e2", &a).unwrap();
        assert!(s.list_pairs().unwrap().is_empty());
    }

    #[test]
    fn llm_mistakes_make_a_negative_pair_without_the_wrong_word() {
        let s = Store::open_in_memory().unwrap();
        let a = analyze(
            "我女儿三岁就会画画了",
            "我女儿三岁就会话画了",
            "我女儿三岁就会画画了",
        );
        apply(&s, "e1", &a).unwrap();
        let p = &s.list_pairs().unwrap()[0];
        assert_eq!((p.count, p.rejected), (0, 1));
        // 「会话」不因为这次进词库
        assert!(s.term_id("会话").unwrap().is_none());
    }

    fn pairs(d: &Diff) -> Vec<(&str, &str)> {
        d.edits
            .iter()
            .filter(|e| e.kind.learnable())
            .map(|e| (e.before.as_str(), e.after.as_str()))
            .collect()
    }

    #[test]
    fn added_punctuation_stays_out_of_the_pair() {
        // 改字的同时补了句号、逗号
        let d = diff("明天记得带电闹", "明天记得带电脑。");
        assert_eq!(pairs(&d), vec![("电闹", "电脑")]);
        let d = diff("这个服务谁来不输", "这个服务谁来部署？");
        assert_eq!(pairs(&d), vec![("不输", "部署")]);
        let d = diff("测试环境满了要扩融", "测试环境满了，要扩容。");
        assert_eq!(pairs(&d), vec![("扩融", "扩容")]);
    }

    #[test]
    fn a_revert_is_recognized_whatever_the_punctuation() {
        let s = Store::open_in_memory().unwrap();
        s.add_pair("来不急", "来不及", PairSource::Manual, false, 3, None)
            .unwrap();
        // 规则层把「来不急」换成了「来不及」；用户改回去，顺手加了逗号（词的边界也变了）
        let a = analyze_in(&s, "你慢慢来不及的", "你慢慢来不及的", "你慢慢来，不急的。").unwrap();
        let r = apply(&s, "e1", &a).unwrap();
        assert!(r.learned.is_empty(), "{:?}", r.learned);
        assert_eq!(r.rejected, vec![("来不急".into(), "来不及".into())]);
        // 同时还改了别处：换回的记否定，别处照常学
        s.add_pair("会画", "会话", PairSource::Manual, false, 1, None)
            .unwrap();
        let a = analyze_in(
            &s,
            "慢慢来不及，带电闹",
            "慢慢来不及，带电闹",
            "慢慢来不急，带电脑",
        )
        .unwrap();
        let r = apply(&s, "e2", &a).unwrap();
        assert_eq!(r.rejected, vec![("来不急".into(), "来不及".into())]);
        assert_eq!(r.learned, vec![("电闹".into(), "电脑".into())]);
        // 没换回：不算
        let a = analyze_in(&s, "这个会话", "这个会话", "这个会话列表").unwrap();
        assert!(a
            .actions
            .iter()
            .all(|x| !matches!(x, Action::Reject { .. })));
    }
}
