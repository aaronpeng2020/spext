//! 规则层：毫秒级、不用 LLM 的整理。
//!
//! Handy 在识别之后已经做了这些（`src-tauri/src/managers/transcription.rs` 的
//! `finalize_transcription_text`，不重写）：简繁转换 → 自定义词替换 → 英文等语言的口头禅
//! （uh、um……，中文一个也没有）→ 英文的口吃合并、多余空白、首尾空白。
//!
//! 这里补中文用户缺的几步，紧接在 Handy 的整理之后、按下面的顺序执行：
//!
//! 1. [`remove_fillers`]：中文口头禅。只删不会是实词的：「呃」「嗯」在哪都删（「呃逆」除外），
//!    「额」「啊」「唔」只在单独成段（两边是标点或首尾）时删。整句只有口头禅时不删（「嗯。」可能就是回答）。
//!    「那个」「就是说」这类可能是实词的交给 LLM。跟随 Handy 的「去除口头禅」开关。
//! 2. [`normalize_punctuation`]：中文语境里的半角标点换成全角（`,` → `，`、`.` → `。`、`...` → `……`），
//!    数字、网址、版本号里的不动。
//! 3. [`fix_spacing`]：中文和英文词之间加一个空格（`用Python写` → `用 Python 写`），纯数字不加
//!    （`3个`、`2024年` 不变）；去掉汉字之间、全角标点两边多余的空格。
//! 4. [`merge_repeated_punctuation`]：连续的中文标点合并（`，，` → `，`、`，。` → `。`、`？？` → `？`）。
//! 5. [`trim`]：去掉首尾空白和开头残留的标点。
//!
//! 每一步都不增删有内容的字（只有第 1 步删口头禅），所以规则层结果可以放心直接粘贴，
//! 也是 LLM 校正失败时的退路。

use crate::text::{is_cjk, is_cjk_stop, is_content, is_fullwidth_punct};

/// 规则层的开关。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuleOptions {
    /// 删中文口头禅（跟随 Handy 的 `filler_word_removal_enabled`；用户自定义了口头禅列表时关掉，
    /// 以用户的列表为准）。
    pub remove_fillers: bool,
}

impl Default for RuleOptions {
    fn default() -> Self {
        Self {
            remove_fillers: true,
        }
    }
}

/// 规则层整理，见模块说明。
pub fn apply(text: &str, options: &RuleOptions) -> String {
    let mut s = if options.remove_fillers {
        remove_fillers(text)
    } else {
        text.to_string()
    };
    s = normalize_punctuation(&s);
    s = fix_spacing(&s);
    s = merge_repeated_punctuation(&s);
    trim(&s)
}

// ---------------------------------------------------------------------------
// 1. 中文口头禅
// ---------------------------------------------------------------------------

/// 单独成段时才删的口头禅字。
const STANDALONE_FILLERS: [char; 5] = ['呃', '嗯', '额', '啊', '唔'];

/// 分段用的标点（半角全角都算）。
fn is_separator(c: char) -> bool {
    is_cjk_stop(c) || matches!(c, ',' | '.' | ';' | ':' | '?' | '!' | '\n')
}

fn is_sentence_end(c: char) -> bool {
    matches!(c, '。' | '？' | '！' | '.' | '?' | '!')
}

/// 删中文口头禅，见模块说明第 1 条。
pub fn remove_fillers(text: &str) -> String {
    // 整句只有口头禅（「嗯。」「啊？」）：可能就是用户要打的回答，不删
    if text
        .chars()
        .filter(|c| is_content(*c))
        .all(|c| STANDALONE_FILLERS.contains(&c))
    {
        return text.to_string();
    }

    // 切成「正文 + 后面的一串标点」
    let mut segments: Vec<(String, String)> = Vec::new();
    let mut body = String::new();
    let mut punct = String::new();
    for c in text.chars() {
        if is_separator(c) {
            punct.push(c);
        } else {
            if !punct.is_empty() {
                segments.push((std::mem::take(&mut body), std::mem::take(&mut punct)));
            }
            body.push(c);
        }
    }
    segments.push((body, punct));

    let mut kept: Vec<(String, String)> = Vec::new();
    for (body, punct) in segments {
        let core = body.trim();
        let only_fillers =
            !core.is_empty() && core.chars().all(|c| STANDALONE_FILLERS.contains(&c));
        let cleaned = if only_fillers {
            String::new()
        } else {
            remove_inline_fillers(&body)
        };
        if cleaned.trim().is_empty() && !core.is_empty() {
            // 删掉这一段；它后面要是句末标点，交给前一段（「可以，嗯。」→「可以。」）
            if let Some(end) = punct.chars().find(|c| is_sentence_end(*c)) {
                if let Some(last) = kept.last_mut() {
                    if !last.1.chars().any(is_sentence_end) {
                        last.1 = end.to_string();
                    }
                }
            }
            continue;
        }
        kept.push((cleaned, punct));
    }

    kept.into_iter().map(|(b, p)| b + &p).collect()
}

/// 段内的「呃」「嗯」（「呃逆」的呃保留）。
fn remove_inline_fillers(body: &str) -> String {
    let chars: Vec<char> = body.chars().collect();
    let mut out = String::with_capacity(body.len());
    for (i, &c) in chars.iter().enumerate() {
        let filler = c == '嗯' || (c == '呃' && chars.get(i + 1) != Some(&'逆'));
        if !filler {
            out.push(c);
        }
    }
    out
}

// ---------------------------------------------------------------------------
// 2. 标点规范化
// ---------------------------------------------------------------------------

fn fullwidth(c: char) -> char {
    match c {
        ',' => '，',
        '.' => '。',
        '?' => '？',
        '!' => '！',
        ';' => '；',
        ':' => '：',
        other => other,
    }
}

fn last_visible(s: &str) -> Option<char> {
    s.chars().rev().find(|c| !c.is_whitespace())
}

fn next_visible(chars: &[char], from: usize) -> Option<char> {
    chars[from.min(chars.len())..]
        .iter()
        .copied()
        .find(|c| !c.is_whitespace())
}

/// `out` 末尾那个英文词（句点前面那个）里有没有点：`e.g`、`Node.js` 这种后面的句点不是句号。
fn last_word_has_dot(out: &str) -> bool {
    let word: String = out
        .chars()
        .rev()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '.')
        .collect();
    word.contains('.')
}

/// 从 `out` 末尾往回到上一个标点（逗号也算），这一分句里有没有汉字。
/// 「……就发现，Oh my god, I forgot my laptop.」最后一个分句是英文，句点不换。
fn clause_has_cjk(out: &str) -> bool {
    out.chars()
        .rev()
        .take_while(|c| !(is_separator(*c)))
        .any(is_cjk)
}

/// 中文语境里的半角标点换成全角，见模块说明第 2 条。
pub fn normalize_punctuation(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        match c {
            ',' | '?' | '!' | ';' | ':' => {
                let prev = last_visible(&out);
                let next = next_visible(&chars, i + 1);
                let cjk_context = prev.is_some_and(is_cjk) || next.is_some_and(is_cjk);
                // `12:30`、`a,b` 这种两边都是英文数字的不动
                let ascii_both_sides = prev.is_some_and(|p| p.is_ascii_alphanumeric())
                    && next.is_some_and(|n| n.is_ascii_alphanumeric())
                    && i > 0
                    && !chars[i - 1].is_whitespace()
                    && chars.get(i + 1).is_some_and(|n| !n.is_whitespace());
                if cjk_context && !ascii_both_sides {
                    out.truncate(out.trim_end().len());
                    out.push(fullwidth(c));
                } else {
                    out.push(c);
                }
                i += 1;
            }
            '.' => {
                let run = chars[i..].iter().take_while(|&&d| d == '.').count();
                let prev = last_visible(&out);
                let next = next_visible(&chars, i + run);
                if run >= 2 {
                    if prev.is_some_and(is_cjk) || next.is_some_and(is_cjk) {
                        out.truncate(out.trim_end().len());
                        out.push_str("……");
                    } else {
                        out.extend(std::iter::repeat_n('.', run));
                    }
                    i += run;
                    continue;
                }
                let glued_next = chars.get(i + 1).copied();
                let to_full = match prev {
                    // 汉字后面的点：句号（后面紧跟英文数字的除外，那是别的用法）
                    Some(p) if is_cjk(p) => !glued_next.is_some_and(|n| n.is_ascii_alphanumeric()),
                    // 英文词或数字后面的点：在中文句子里、且后面是汉字或文本结尾，才算句号
                    Some(p) if p.is_ascii_alphanumeric() => {
                        !glued_next.is_some_and(|n| n.is_ascii_alphanumeric())
                            && (next.is_none() || next.is_some_and(is_cjk))
                            && clause_has_cjk(&out)
                            && !last_word_has_dot(&out)
                    }
                    _ => false,
                };
                if to_full {
                    out.truncate(out.trim_end().len());
                    out.push('。');
                } else {
                    out.push('.');
                }
                i += 1;
            }
            _ => {
                out.push(c);
                i += 1;
            }
        }
    }
    out
}

// ---------------------------------------------------------------------------
// 3. 中英文间距
// ---------------------------------------------------------------------------

fn is_latin_token_char(c: char) -> bool {
    c.is_ascii_alphanumeric()
        || matches!(
            c,
            '_' | '-' | '+' | '.' | '#' | '/' | '&' | '\'' | '@' | '%' | '$'
        )
}

enum Run {
    /// 连续的英文、数字和常见连接符；`bool`：里面有没有字母（纯数字不加空格）
    Latin(String, bool),
    Space,
    Other(char),
}

/// 中英文之间加空格、去掉多余空格，见模块说明第 3 条。
pub fn fix_spacing(text: &str) -> String {
    let mut runs: Vec<Run> = Vec::new();
    for c in text.chars() {
        if c.is_whitespace() && c != '\n' {
            if !matches!(runs.last(), Some(Run::Space)) {
                runs.push(Run::Space);
            }
        } else if is_latin_token_char(c) {
            if let Some(Run::Latin(s, letter)) = runs.last_mut() {
                s.push(c);
                *letter |= c.is_ascii_alphabetic();
            } else {
                runs.push(Run::Latin(c.to_string(), c.is_ascii_alphabetic()));
            }
        } else {
            runs.push(Run::Other(c));
        }
    }

    let first_char = |run: &Run| match run {
        Run::Latin(s, _) => s.chars().next(),
        Run::Other(c) => Some(*c),
        Run::Space => None,
    };

    let mut out = String::with_capacity(text.len() + 8);
    for (i, run) in runs.iter().enumerate() {
        match run {
            Run::Space => {
                let prev = out.chars().next_back();
                let next = runs[i + 1..].iter().find_map(first_char);
                let keep = match (prev, next) {
                    (Some(p), Some(n)) => {
                        p != '\n'
                            && n != '\n'
                            && !is_fullwidth_punct(p)
                            && !is_fullwidth_punct(n)
                            && !(is_cjk(p) && is_cjk(n))
                    }
                    _ => false,
                };
                if keep {
                    out.push(' ');
                }
            }
            Run::Latin(s, has_letter) => {
                if *has_letter && out.chars().next_back().is_some_and(is_cjk) {
                    out.push(' ');
                }
                out.push_str(s);
            }
            Run::Other(c) => {
                if is_cjk(*c) {
                    if let Some(Run::Latin(_, true)) = i.checked_sub(1).map(|j| &runs[j]) {
                        out.push(' ');
                    }
                }
                out.push(*c);
            }
        }
    }
    out
}

// ---------------------------------------------------------------------------
// 4. 重复标点
// ---------------------------------------------------------------------------

fn merge_run(run: &[char]) -> String {
    if run.len() == 1 {
        return run.iter().collect();
    }
    // 问号、叹号按出现顺序各留一个（「？！」保留）
    let mut marks = String::new();
    for &c in run {
        if matches!(c, '？' | '！') && !marks.contains(c) {
            marks.push(c);
        }
    }
    if !marks.is_empty() {
        return marks;
    }
    for c in ['。', '；', '：', '，'] {
        if run.contains(&c) {
            return c.to_string();
        }
    }
    '、'.to_string()
}

/// 连续的中文标点合并成一个，见模块说明第 4 条。
pub fn merge_repeated_punctuation(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut run: Vec<char> = Vec::new();
    for c in text.chars() {
        if is_cjk_stop(c) {
            run.push(c);
            continue;
        }
        if !run.is_empty() {
            out.push_str(&merge_run(&run));
            run.clear();
        }
        out.push(c);
    }
    if !run.is_empty() {
        out.push_str(&merge_run(&run));
    }
    out
}

// ---------------------------------------------------------------------------
// 5. 首尾
// ---------------------------------------------------------------------------

/// 去掉首尾空白和开头残留的标点（删口头禅后可能剩下「，我觉得」）。
pub fn trim(text: &str) -> String {
    text.trim()
        .trim_start_matches(|c: char| {
            c.is_whitespace() || is_cjk_stop(c) || matches!(c, ',' | '.' | ';' | ':')
        })
        .trim_end()
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rules(s: &str) -> String {
        apply(s, &RuleOptions::default())
    }

    #[test]
    fn removes_chinese_fillers_conservatively() {
        assert_eq!(rules("嗯，我觉得可以"), "我觉得可以");
        assert_eq!(rules("这个功能呃下周再上线吧"), "这个功能下周再上线吧");
        assert_eq!(rules("我觉得，呃，这个方案还行"), "我觉得，这个方案还行");
        assert_eq!(
            rules("呃，帮我写一封邮件，嗯，跟客户说一下"),
            "帮我写一封邮件，跟客户说一下"
        );
        assert_eq!(rules("可以，嗯。"), "可以。");
        assert_eq!(rules("啊，那个方案不行"), "那个方案不行");
        // 实词里的字不动
        assert_eq!(rules("额外的费用"), "额外的费用");
        assert_eq!(rules("好啊，没问题"), "好啊，没问题");
        assert_eq!(rules("他打呃逆了"), "他打呃逆了");
        // 整句只有口头禅：可能就是回答，不删
        assert_eq!(rules("嗯。"), "嗯。");
        assert_eq!(rules("嗯嗯"), "嗯嗯");
    }

    #[test]
    fn fillers_follow_the_switch() {
        let off = RuleOptions {
            remove_fillers: false,
        };
        assert_eq!(apply("嗯，我觉得可以", &off), "嗯，我觉得可以");
    }

    #[test]
    fn converts_punctuation_in_chinese_context() {
        assert_eq!(rules("我觉得,这个不错."), "我觉得，这个不错。");
        assert_eq!(rules("你吃了吗?"), "你吃了吗？");
        assert_eq!(rules("注意:明天开会"), "注意：明天开会");
        assert_eq!(rules("然后...就没有然后了"), "然后……就没有然后了");
        assert_eq!(rules("我在学 Python."), "我在学 Python。");
        assert_eq!(rules("用 Python,不用 Java"), "用 Python，不用 Java");
        // 中文句子里夹着的英文分句，句点不换（Handy 的 #2239 用例）
        assert_eq!(
            rules("结果一打开电脑就发现，Oh my god, I forgot to charge my laptop last night."),
            "结果一打开电脑就发现，Oh my god, I forgot to charge my laptop last night."
        );
    }

    #[test]
    fn leaves_ascii_punctuation_in_numbers_and_english() {
        assert_eq!(
            rules("版本号改成 2.0.1，下周三发布"),
            "版本号改成 2.0.1，下周三发布"
        );
        assert_eq!(rules("会议在 12:30 开始"), "会议在 12:30 开始");
        assert_eq!(rules("一共 1,000 块"), "一共 1,000 块");
        assert_eq!(
            rules("Hello, world. How are you?"),
            "Hello, world. How are you?"
        );
        assert_eq!(rules("看 Node.js 的文档"), "看 Node.js 的文档");
        assert_eq!(rules("比如 e.g."), "比如 e.g.");
        assert_eq!(rules("打开 www.spext.ai 看看"), "打开 www.spext.ai 看看");
    }

    #[test]
    fn spaces_between_chinese_and_english() {
        assert_eq!(
            rules("帮我把这个PR merge到main分支"),
            "帮我把这个 PR merge 到 main 分支"
        );
        assert_eq!(rules("用C++写的代码"), "用 C++ 写的代码");
        assert_eq!(rules("用5G网络"), "用 5G 网络");
        // 纯数字不加
        assert_eq!(rules("3个人在2024年"), "3个人在2024年");
        assert_eq!(rules("涨了50%的用户"), "涨了50%的用户");
        // 全角标点两边不留空格，汉字之间不留空格
        assert_eq!(rules("我用 Python ， 你用 Go 。"), "我用 Python，你用 Go。");
        assert_eq!(rules("我 们 走 吧"), "我们走吧");
        assert_eq!(rules("（Python）很好"), "（Python）很好");
        // 已经对的不变
        assert_eq!(
            rules("我用 Claude Code 写代码，用 Cursor 看 diff"),
            "我用 Claude Code 写代码，用 Cursor 看 diff"
        );
    }

    #[test]
    fn merges_repeated_punctuation() {
        assert_eq!(rules("好的，，我知道了。。"), "好的，我知道了。");
        assert_eq!(rules("真的吗？？"), "真的吗？");
        assert_eq!(rules("真的吗？！"), "真的吗？！");
        assert_eq!(rules("我知道了，。"), "我知道了。");
        assert_eq!(rules("我知道了。，然后"), "我知道了。然后");
    }

    #[test]
    fn trims_leading_punctuation_and_space() {
        assert_eq!(rules("  ，我觉得可以  "), "我觉得可以");
        assert_eq!(rules(""), "");
        assert_eq!(rules("   "), "");
    }

    #[test]
    fn plain_text_is_unchanged() {
        for s in [
            "今天天气不错，我们下午出去走走吧。",
            "Please review my pull request when you have time.",
            "这个 bug 在 iOS 上能复现，Android 上没问题",
            "内存占用从 800 MB 降到了 300 MB",
        ] {
            assert_eq!(rules(s), s);
        }
    }

    #[test]
    fn is_idempotent() {
        for s in [
            "嗯，帮我把这个PR merge到main分支,好吗?",
            "我在学Python...真的,,很难.",
            "呃那个，用C++写，，然后。",
        ] {
            let once = rules(s);
            assert_eq!(rules(&once), once, "{s}");
        }
    }
}
