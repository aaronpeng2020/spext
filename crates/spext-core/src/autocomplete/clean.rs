//! 联想的清理和截断：模型续写出来的一段话 → 实际显示的灰字，或者「不显示」和原因。
//!
//! 阶段 0 记录的毛病（docs/phase0/autocomplete-prototype.md 1.3）逐条对应：复读前文、复读自己、
//! 陈述写成疑问、给 AI 下指令的语料腔、格式串台（聊天里冒出 markdown）、编造日期时间、截在词中间。
//! 规则都是「截到第一个毛病之前」：前面还有能用的就显示前面，什么都不剩才不显示。

use super::{units, HideReason, MAX_UNITS};
use crate::text::is_cjk;
use std::ops::Range;

/// 清理的输入。
#[derive(Debug, Clone, Copy, Default)]
pub struct Input<'a> {
    /// 光标前的文字（窗口，含用户打了一半的单词）。灰字接在它后面。
    pub before: &'a str,
    /// 模型的续写原文。
    pub raw: &'a str,
    /// 从提示词里拆出来的「没打完的部分」（[`super::window::Window::partial`]）。续写必须以它开头。
    pub partial: &'a str,
    /// 放进提示词的个人化内容（历史、词库）。里面有的数字、日期不算编造。
    pub known: &'a str,
    /// 生成是自然停下的（遇到换行或结束符），不是到了长度上限。上限截断时最后一个词可能不完整。
    pub complete: bool,
}

/// 清理结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cleaned {
    /// 要显示的灰字（已经按前文的习惯补好开头的空格）。
    pub text: String,
    /// 灰字对应续写原文的哪一段（算置信度用，见 [`super::confidence`]）。
    pub range: Range<usize>,
}

pub fn clean(inp: &Input) -> Result<Cleaned, HideReason> {
    let raw = inp.raw;
    // 1. 用户打了一半的单词：续写必须以它开头，显示时去掉
    let mut start = 0;
    if !inp.partial.is_empty() {
        start = strip_prefix_ci(raw, inp.partial).ok_or(HideReason::PartialMismatch)?;
    }
    // 2. 只要第一行
    let line_end = raw[start..]
        .find(['\n', '\r'])
        .map(|i| start + i)
        .unwrap_or(raw.len());
    let line_complete = line_end < raw.len() || inp.complete;
    // 3. 去掉开头和前文结尾重复的部分（模型把前文最后几个字又写了一遍）
    if inp.partial.is_empty() {
        start += overlap(inp.before, &raw[start..line_end]);
    }
    let mut end = line_end;

    // 4. 逐项找毛病，截到第一个毛病之前
    let mut reason = None;
    let checks: [(HideReason, Option<usize>); 5] = {
        let s = &raw[start..end];
        [
            (HideReason::Format, find_format(s, inp.before)),
            (HideReason::Instruction, find_instruction(s)),
            (HideReason::Repeat, find_self_repeat(s)),
            (HideReason::Repeat, find_before_repeat(s, inp.before)),
            (
                HideReason::Invented,
                find_invented(s, inp.before, inp.known),
            ),
        ]
    };
    for (r, at) in checks {
        if let Some(at) = at {
            if start + at < end {
                end = start + at;
                reason = Some(r);
            }
        }
    }
    let cut_by_check = end < line_end;

    // 5. 截到一句话或一个短语、不截在词中间
    let s = &raw[start..end];
    end = start + truncate(s, line_complete || cut_by_check);
    // 被毛病截断的停在半句中间（「多个容器，每个容器」）：退回上一个逗号
    if cut_by_check {
        let mid_word = !word_boundary(&raw[start..line_end], end - start);
        end = start + back_to_clause(&raw[start..end], mid_word);
    }

    // 6. 陈述续成疑问
    if !question_context(inp.before) {
        if let Some(at) = find_question(&raw[start..end]) {
            end = start + at;
            reason = Some(HideReason::Question);
        }
    }

    let shown = raw[start..end].trim_end();
    end = start + shown.len();
    if units(shown) == 0 {
        return Err(reason.unwrap_or(HideReason::Empty));
    }
    Ok(Cleaned {
        text: join(inp.before, shown),
        range: start..end,
    })
}

/// `s` 以 `prefix` 开头（英文字母不区分大小写）时返回 `prefix` 在 `s` 里占的字节数。
fn strip_prefix_ci(s: &str, prefix: &str) -> Option<usize> {
    let mut it = s.char_indices();
    for p in prefix.chars() {
        let (_, c) = it.next()?;
        if !(c == p || (c.is_ascii() && p.is_ascii() && c.eq_ignore_ascii_case(&p))) {
            return None;
        }
    }
    Some(it.next().map(|(i, _)| i).unwrap_or(s.len()))
}

/// 续写开头和前文结尾重复的长度（字节）：最长的 k（至少 2 个字、要有内容）使前文以 `s` 的前 k 个字结尾。
fn overlap(before: &str, s: &str) -> usize {
    let s_chars: Vec<(usize, char)> = s.char_indices().collect();
    let max = s_chars.len().min(before.chars().count()).min(40);
    for k in (2..=max).rev() {
        let end = s_chars.get(k).map(|(i, _)| *i).unwrap_or(s.len());
        let head = &s[..end];
        if crate::text::content_len(head) >= 2 && before.ends_with(head) {
            return end;
        }
    }
    0
}

/// markdown 之类的格式记号（前文里本来就有的不算）。
fn find_format(s: &str, before: &str) -> Option<usize> {
    const MARKS: [&str; 8] = ["`", "**", "](", "</", "<br", "\\n", "$$", "###"];
    MARKS
        .iter()
        .filter(|m| !before.contains(**m))
        .filter_map(|m| s.find(m))
        .min()
}

/// 给 AI 下指令的话（训练语料里的提问腔）。
fn find_instruction(s: &str) -> Option<usize> {
    const MARKS: [&str; 30] = [
        "帮我润色",
        "帮我改",
        "帮我写",
        "帮我翻译",
        "帮我总结",
        "帮我修改",
        "帮我优化",
        "帮我检查",
        "帮我回复",
        "润色一下",
        "改写成",
        "改写一下",
        "扩写",
        "翻译成",
        "总结一下",
        "怎么回复",
        "如何回复",
        "该怎么回",
        "要求语言",
        "要求：",
        "字以内",
        "字左右",
        "以下是",
        "请回答",
        "回答问题",
        "参考答案",
        "AI助手",
        "AI 助手",
        "As an AI",
        "Please rewrite",
    ];
    MARKS.iter().filter_map(|m| s.find(m)).min()
}

fn is_clause_punct(c: char) -> bool {
    matches!(
        c,
        '，' | '。' | '！' | '？' | '；' | '、' | '：' | ',' | '!' | '?' | ';' | ':'
    )
}

/// 复读自己：同一个分句（至少 2 个字）第二次出现的位置。
fn find_self_repeat(s: &str) -> Option<usize> {
    let mut seen: Vec<&str> = Vec::new();
    let mut clause_start = 0;
    for (i, c) in s.char_indices().chain(std::iter::once((s.len(), '。'))) {
        if i == s.len() || is_clause_punct(c) {
            let clause = s[clause_start..i].trim();
            if units(clause) >= 2 {
                if seen.contains(&clause) {
                    return Some(clause_start);
                }
                seen.push(clause);
            }
            clause_start = i + c.len_utf8();
        }
    }
    None
}

/// 复读前文：续写里连续 4 个汉字（或连续 3 个英文词）在前文最后 200 个字里出现过，返回它的位置。
fn find_before_repeat(s: &str, before: &str) -> Option<usize> {
    let tail_start = before
        .char_indices()
        .rev()
        .nth(199)
        .map(|(i, _)| i)
        .unwrap_or(0);
    let tail = &before[tail_start..];
    let chars: Vec<(usize, char)> = s.char_indices().collect();
    for w in chars.windows(4) {
        if w.iter().all(|(_, c)| is_cjk(*c)) {
            let end = w[3].0 + w[3].1.len_utf8();
            if tail.contains(&s[w[0].0..end]) {
                return Some(w[0].0);
            }
        }
    }
    // 英文：连续 3 个词
    let lower_tail = tail.to_ascii_lowercase();
    let words: Vec<(usize, &str)> = word_spans(s);
    for w in words.windows(3) {
        let phrase = format!("{} {} {}", w[0].1, w[1].1, w[2].1).to_ascii_lowercase();
        if lower_tail.contains(&phrase) {
            return Some(w[0].0);
        }
    }
    None
}

/// 以空白分开的英文词（字节位置、词）。
fn word_spans(s: &str) -> Vec<(usize, &str)> {
    let mut out = Vec::new();
    let mut start = None;
    for (i, c) in s.char_indices().chain(std::iter::once((s.len(), ' '))) {
        let w = c.is_ascii_alphanumeric() || matches!(c, '\'' | '-');
        match (w, start) {
            (true, None) => start = Some(i),
            (false, Some(st)) => {
                out.push((st, &s[st..i]));
                start = None;
            }
            _ => {}
        }
    }
    out
}

/// 编造的日期时间：数字后面跟着「月、日、号、年、点、时、:」，而这个数字前文和个人化内容里都没有。
fn find_invented(s: &str, before: &str, known: &str) -> Option<usize> {
    let chars: Vec<(usize, char)> = s.char_indices().collect();
    let mut i = 0;
    while i < chars.len() {
        if !chars[i].1.is_ascii_digit() {
            i += 1;
            continue;
        }
        let st = chars[i].0;
        let mut j = i;
        while j < chars.len() && (chars[j].1.is_ascii_digit() || chars[j].1 == '.') {
            j += 1;
        }
        let num_end = chars.get(j).map(|(p, _)| *p).unwrap_or(s.len());
        let num = &s[st..num_end];
        let next = chars[j..].iter().map(|(_, c)| *c).find(|c| *c != ' ');
        let date_like = matches!(
            next,
            Some('月' | '日' | '号' | '年' | '点' | '时' | ':' | '：' | '/')
        );
        if date_like && !before.contains(num) && !known.contains(num) {
            // 连同前面紧挨着的空白一起截掉
            return Some(s[..st].trim_end().len());
        }
        i = j.max(i + 1);
    }
    None
}

fn is_sentence_end(s: &str, i: usize, c: char) -> bool {
    match c {
        '。' | '！' | '？' | '!' | '?' | '…' => true,
        // 英文句号：后面是空白或结尾、前面是字母（不是 6.9、Node.js）
        '.' => {
            let prev_letter = s[..i]
                .chars()
                .last()
                .is_some_and(|p| p.is_ascii_alphabetic() || is_cjk(p));
            let next = s[i + 1..].chars().next();
            prev_letter && next.is_none_or(|n| n.is_whitespace())
        }
        _ => false,
    }
}

/// 截断：到第一句话结束为止，最多 [`MAX_UNITS`] 个字；超出时在最后一个分句标点处断，
/// 没有合适的标点就按词边界断（中文用 jieba 分词）。`complete` 为假时最后一个词可能不完整，去掉它。
/// 返回保留的字节数。
/// 不以标点结尾时退到最后一个分句标点之后（剩下至少 3 个字）。截在一个词中间时（`mid_word`，
/// 「SenseVoice 好，英|文识别」）剩下不到 3 个字也退（「好，」）。没有标点就不动。
fn back_to_clause(s: &str, mid_word: bool) -> usize {
    let t = s.trim_end();
    if t.ends_with(is_clause_or_end) {
        return s.len();
    }
    let cuts: Vec<usize> = t
        .char_indices()
        .filter(|&(_, c)| is_clause_or_end(c))
        .map(|(i, c)| i + c.len_utf8())
        .filter(|&cut| units(&t[..cut]) >= 1)
        .collect();
    let long = cuts.iter().rev().find(|&&cut| units(&t[..cut]) >= 3);
    let pick = if mid_word { long.or(cuts.last()) } else { long };
    pick.copied().unwrap_or(s.len())
}

/// `pos` 是不是 `s` 分词后的一个词边界。
fn word_boundary(s: &str, pos: usize) -> bool {
    if pos == 0 || pos >= s.len() {
        return true;
    }
    let mut acc = 0;
    for w in segment(s) {
        if acc == pos {
            return true;
        }
        if acc > pos {
            return false;
        }
        acc += w.len();
    }
    acc == pos
}

fn is_clause_or_end(c: char) -> bool {
    matches!(
        c,
        '，' | '、' | '；' | '：' | '。' | '！' | '？' | ',' | ';' | ':' | '.' | '!' | '?'
    )
}

fn truncate(s: &str, complete: bool) -> usize {
    let mut last_clause = None;
    let mut over = None;
    let mut iter = s.char_indices().peekable();
    while let Some((i, c)) = iter.next() {
        let end = i + c.len_utf8();
        if units(&s[..end]) > MAX_UNITS {
            over = Some(i);
            break;
        }
        if is_sentence_end(s, i, c) {
            // 句末标点后面紧跟的右引号、右括号也带上
            let mut e = end;
            while let Some((j, n)) = iter.peek().copied() {
                if matches!(n, '”' | '」' | '』' | '）' | ')' | '"' | '’') {
                    e = j + n.len_utf8();
                    iter.next();
                } else {
                    break;
                }
            }
            return e;
        }
        if matches!(c, '，' | '、' | '；' | '：' | ',' | ';' | ':') {
            last_clause = Some(end);
        }
    }
    let Some(over) = over else {
        if complete {
            return s.len();
        }
        // 到了生成长度上限：最后一个词可能只出了一半
        return drop_last_word(s);
    };
    if let Some(cut) = last_clause {
        if units(&s[..cut]) >= 3 {
            return cut;
        }
    }
    // 按词边界：整词累加，不超过上限
    let mut acc = 0;
    for w in segment(s) {
        if units(&s[..acc + w.len()]) > MAX_UNITS {
            break;
        }
        acc += w.len();
    }
    if acc == 0 {
        over
    } else {
        acc
    }
}

fn drop_last_word(s: &str) -> usize {
    let words = segment(s);
    if words.len() <= 1 {
        return s.len();
    }
    s.len() - words.last().map(|w| w.len()).unwrap_or(0)
}

/// 分词（jieba，裁过的词典，见 [`crate::lexicon::dict`]）。返回的片段首尾相接正好是 `s`。
pub(crate) fn segment(s: &str) -> Vec<&str> {
    crate::lexicon::dict::get()
        .jieba()
        .cut(s, false)
        .into_iter()
        .map(|t| t.word)
        .collect()
}

/// 前文的当前这句有没有疑问的意思。
fn question_context(before: &str) -> bool {
    let cur = before
        .rfind(['。', '！', '？', '!', '?', '\n'])
        .map(|i| {
            let c = before[i..].chars().next().map(char::len_utf8).unwrap_or(1);
            &before[i + c..]
        })
        .unwrap_or(before);
    const CUES: [&str; 28] = [
        "吗",
        "你觉得",
        "你看",
        "想问",
        "呢",
        "么",
        "能不能",
        "可不可以",
        "是不是",
        "有没有",
        "要不要",
        "会不会",
        "行不行",
        "好不好",
        "怎么",
        "怎样",
        "如何",
        "为什么",
        "为啥",
        "什么",
        "哪",
        "谁",
        "多少",
        "是否",
        "请问",
        "?",
        "？",
        "几",
    ];
    CUES.iter().any(|c| cur.contains(c))
}

/// 疑问句（含「如何、什么、怎么……」并以问号结尾的分句）的开头。「方便吗？」这种是非问不算。
fn find_question(s: &str) -> Option<usize> {
    const WH: [&str; 12] = [
        "如何",
        "什么",
        "怎么",
        "怎样",
        "为什么",
        "为啥",
        "哪些",
        "哪个",
        "哪里",
        "是否",
        "多少",
        "几个",
    ];
    let mut clause_start = 0;
    for (i, c) in s.char_indices() {
        if matches!(c, '？' | '?') {
            let clause = &s[clause_start..i];
            if WH.iter().any(|w| clause.contains(w)) {
                return Some(clause_start);
            }
        }
        if is_clause_punct(c) {
            clause_start = i + c.len_utf8();
        }
    }
    None
}

fn is_latin(c: char) -> bool {
    c.is_ascii_alphanumeric()
}

/// 前文里中英文之间加不加空格：数一数两种写法，有空格的不少于没空格的（或者都没有）就加。
pub fn spaced_style(before: &str) -> bool {
    let chars: Vec<char> = before.chars().collect();
    let (mut with, mut without) = (0, 0);
    for i in 1..chars.len() {
        let (a, b) = (chars[i - 1], chars[i]);
        if (is_cjk(a) && is_latin(b)) || (is_latin(a) && is_cjk(b)) {
            without += 1;
        }
        if i >= 2 && b != ' ' && a == ' ' {
            let p = chars[i - 2];
            if (is_cjk(p) && is_latin(b)) || (is_latin(p) && is_cjk(b)) {
                with += 1;
            }
        }
    }
    with >= without
}

/// 灰字内部的中英文间距统一成 `spaced` 的写法。
fn set_spacing(s: &str, spaced: bool) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len() + 4);
    for (i, &c) in chars.iter().enumerate() {
        if c == ' ' && !spaced {
            let prev = out.chars().last();
            let next = chars.get(i + 1).copied();
            if let (Some(p), Some(n)) = (prev, next) {
                if (is_cjk(p) && is_latin(n)) || (is_latin(p) && is_cjk(n)) {
                    continue;
                }
            }
        }
        if spaced {
            if let Some(p) = out.chars().last() {
                if (is_cjk(p) && is_latin(c)) || (is_latin(p) && is_cjk(c)) {
                    out.push(' ');
                }
            }
        }
        out.push(c);
    }
    out
}

/// 接到前文后面：开头的空格按前文的习惯补上或去掉，灰字内部的中英文间距也统一。
fn join(before: &str, shown: &str) -> String {
    let spaced = spaced_style(before);
    let body = set_spacing(shown.trim_start(), spaced);
    let Some(last) = before.chars().last() else {
        return body;
    };
    if last.is_whitespace() {
        return body;
    }
    let Some(first) = body.chars().next() else {
        return body;
    };
    let junction = (is_cjk(last) && is_latin(first)) || (is_latin(last) && is_cjk(first));
    if junction {
        return if spaced { format!(" {body}") } else { body };
    }
    // 英文接英文：保留模型给的空格（「Hello」+「 world」），其他情况不要开头的空格
    let model_space = shown.starts_with(char::is_whitespace);
    if model_space && is_latin(last) && is_latin(first) {
        format!(" {body}")
    } else {
        body
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cut_by_a_check_backs_off_to_the_last_comma() {
        // 「可以包含」是前文里的：截在那里会留下半句，退回逗号
        let out = clean(&Input {
            before: "在 Kubernetes 里，每个 Pod 可以包含",
            raw: "多个容器，每个容器可以包含多个",
            partial: "",
            known: "",
            complete: false,
        })
        .unwrap();
        assert_eq!(out.text, "多个容器，");
        // 编造的日期前也一样
        let out = clean(&Input {
            before: "这次 offsite 的 agenda 已经发到大家的",
            raw: "邮箱了，大家可以在 2025 年 1 月 20 日",
            partial: "",
            known: "",
            complete: false,
        })
        .unwrap();
        assert_eq!(out.text, "邮箱了，");
        // 没有逗号可退：保留
        assert_eq!(
            back_to_clause("后端收到客户端发送的", true),
            "后端收到客户端发送的".len()
        );
        assert_eq!(back_to_clause("好，", true), "好，".len());
        assert_eq!(back_to_clause(" 好，英", true), " 好，".len());
        assert_eq!(
            back_to_clause("等我，我明天再补上", false),
            "等我，我明天再补上".len()
        );
        assert!(!word_boundary(" 好，英文识别", " 好，英".len()));
        assert!(word_boundary(" 好，英文识别", " 好，".len()));
    }

    fn run(before: &str, raw: &str) -> Result<String, HideReason> {
        clean(&Input {
            before,
            raw,
            complete: true,
            ..Default::default()
        })
        .map(|c| c.text)
    }

    #[test]
    fn good_suggestions_pass_through() {
        assert_eq!(
            run("附件是本月的工作总结，请您", "审阅，如有问题，请指正。").unwrap(),
            "审阅，如有问题，请指正。"
        );
        assert_eq!(
            run("这个 dashboard 加载太慢了，能不能加个", "缓存？").unwrap(),
            "缓存？"
        );
        assert_eq!(
            run("明天的 meeting 改到下午三点了，你那边", "方便吗？").unwrap(),
            "方便吗？"
        );
    }

    #[test]
    fn only_the_first_line_and_first_sentence() {
        assert_eq!(
            run("您好，关于报价单，我们", "已收到。谢谢！\n下一行").unwrap(),
            "已收到。"
        );
    }

    #[test]
    fn long_output_is_cut_at_a_clause_or_a_word() {
        // 超过 12 个字：在最后一个逗号处断
        assert_eq!(
            run(
                "不好意思刚才在开会，你说的那个事情",
                "，我这边已经跟领导沟通好了，他那边也同意了"
            )
            .unwrap(),
            "，我这边已经跟领导沟通好了，"
        );
        // 没有标点：按词边界断，不截在「根目录」中间
        let out = run(
            "然后把 dist 目录",
            "下的文件放到你的项目根目录里面去就可以了",
        )
        .unwrap();
        assert!(units(&out) <= MAX_UNITS, "{out}");
        assert!(!out.ends_with("根目"), "{out}");
    }

    #[test]
    fn a_cut_off_generation_drops_the_half_word() {
        let out = clean(&Input {
            before: "然后把 dist 目录",
            raw: "下的文件放到项目根目",
            complete: false,
            ..Default::default()
        })
        .unwrap();
        assert!(out.text.starts_with("下的文件放到项目"), "{}", out.text);
        assert!(!out.text.ends_with("根目"), "{}", out.text);
    }

    #[test]
    fn repeating_the_context_is_cut_or_hidden() {
        assert_eq!(
            run("这个功能上线以后，客服那边反馈说", "，这个功能上线以后，").unwrap_err(),
            HideReason::Repeat
        );
        // 开头和前文结尾重叠的部分去掉
        assert_eq!(run("我们下周", "下周一开会。").unwrap(), "一开会。");
    }

    #[test]
    fn repeating_itself_is_cut() {
        let out = run("我看天气预报说周六", "有雨，周日有雨，周日有雨，周日有雨").unwrap();
        assert_eq!(out, "有雨，周日有雨，");
    }

    #[test]
    fn statements_turned_into_questions_are_hidden() {
        assert_eq!(
            run("如果配置文件不存在，程序会", "如何处理？").unwrap_err(),
            HideReason::Question
        );
        assert_eq!(
            run("数据库连接池的大小应根据", "什么因素进行调整？").unwrap_err(),
            HideReason::Question
        );
        // 前文本来就在问
        assert_eq!(run("你觉得这个方案", "怎么样？").unwrap(), "怎么样？");
        // 前面有能用的就留前面
        assert_eq!(
            run("程序会", "直接退出，为什么会这样？").unwrap(),
            "直接退出，"
        );
    }

    #[test]
    fn instruction_tone_is_hidden() {
        assert_eq!(
            run("附件是本月的工作总结，请您", "帮我润色一下，要求语言简洁，").unwrap_err(),
            HideReason::Instruction
        );
        assert_eq!(
            run("你们先吃吧，不用", "等我，我明天再补上怎么回复").unwrap(),
            "等我，我明天再补上"
        );
    }

    #[test]
    fn markdown_in_plain_text_is_hidden() {
        assert_eq!(
            run(
                "这个 bug 我昨天 debug 了一晚上，最后发现是",
                "`get` 方法里 `this` 指向了"
            )
            .unwrap_err(),
            HideReason::Format
        );
        // 前文本来就用反引号
        assert!(run("调用 `foo` 之后再调", "`bar` 就行。").is_ok());
    }

    #[test]
    fn invented_dates_are_hidden() {
        assert_eq!(
            run(
                "本周的 sprint review 安排在",
                "10 月 12 日（周五）下午 14:00 进行，"
            )
            .unwrap_err(),
            HideReason::Invented
        );
        // 个人化内容里有的数字不算编造
        let out = clean(&Input {
            before: "评测结果出来了，1.7B 的 MER 是",
            raw: "6.9%，比 SenseVoice 好不少，",
            known: "MER 6.9%",
            complete: true,
            ..Default::default()
        })
        .unwrap();
        assert_eq!(out.text, " 6.9%，比 SenseVoice 好不少，");
        // 前文里有的时间也不算
        // 前文「3 点」带空格，接上的灰字也带
        assert_eq!(
            run("会议 3 点开始，3", "点半结束。").unwrap(),
            " 点半结束。"
        );
    }

    #[test]
    fn half_typed_words_are_completed() {
        let out = clean(&Input {
            before: "我在用 Cur",
            raw: " Cursor 写代码，",
            partial: " Cur",
            complete: true,
            ..Default::default()
        })
        .unwrap();
        assert_eq!(out.text, "sor 写代码，");
        assert_eq!(&" Cursor 写代码，"[out.range.clone()], "sor 写代码，");
        // 大小写不同也认
        let out = clean(&Input {
            before: "用 cur",
            raw: " Cursor",
            partial: " cur",
            complete: true,
            ..Default::default()
        })
        .unwrap();
        assert_eq!(out.text, "sor");
        // 没以这半个词开头
        assert_eq!(
            clean(&Input {
                before: "用 Cur",
                raw: " VS Code",
                partial: " Cur",
                complete: true,
                ..Default::default()
            })
            .unwrap_err(),
            HideReason::PartialMismatch
        );
    }

    #[test]
    fn spaces_between_chinese_and_english_follow_the_context() {
        // 前文有空格的习惯：补空格
        assert_eq!(
            run("我在用 Cursor 写代码，感觉比", "VS Code好用很多，").unwrap(),
            " VS Code 好用很多，"
        );
        // 前文不加空格：去掉
        assert_eq!(
            run("我在用Cursor写代码，感觉比", " VS Code 好用很多，").unwrap(),
            "VS Code好用很多，"
        );
        // 英文接英文保留模型给的空格
        assert_eq!(run("Thanks for the", " update.").unwrap(), " update.");
        // 前文以空格结尾时不再加
        assert_eq!(
            clean(&Input {
                before: "Hi team, ",
                raw: " please review.",
                partial: " ",
                complete: true,
                ..Default::default()
            })
            .unwrap()
            .text,
            "please review."
        );
    }

    #[test]
    fn nothing_left_is_empty() {
        assert_eq!(run("你好", "\n下一行").unwrap_err(), HideReason::Empty);
        assert_eq!(run("你好", "。").unwrap_err(), HideReason::Empty);
    }

    #[test]
    fn the_range_points_at_the_shown_part() {
        let raw = "审阅，如有问题，请指正。\n";
        let out = clean(&Input {
            before: "请您",
            raw,
            complete: true,
            ..Default::default()
        })
        .unwrap();
        assert_eq!(&raw[out.range], "审阅，如有问题，请指正。");
    }

    #[test]
    fn style_detection() {
        assert!(spaced_style("用 Cursor 写"));
        assert!(!spaced_style("用Cursor写"));
        assert!(spaced_style("纯中文"));
    }
}
