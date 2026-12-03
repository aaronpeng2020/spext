//! 取窗口：光标前的文字太长时只取最后一段，并把结尾没打完的英文单词拆出来。
//!
//! **起点要稳**：llama-server 只能复用和上一次请求相同的前缀。如果每次都取「最后 N 个字」，
//! 用户每打一个字窗口起点就后移一个字，缓存全部失效。所以起点按固定步长成块移动：
//! 文字超出上限时一次扔掉整块，再往后对齐到最近的句子边界。只要用户在后面接着打，
//! 同一块内起点不变；跨过步长时整段重算一次。

/// 一次续写用的窗口。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Window<'a> {
    /// 交给模型的前文（不含 `partial`）。
    pub prompt: &'a str,
    /// 结尾的空白和没打完的英文单词（例如 `" Cur"`）；续写必须以它开头，显示时去掉它。可以是空串。
    pub partial: &'a str,
    /// 窗口在原文里的起点（字节）。
    pub start: usize,
}

/// 截窗口：最多 `max_chars` 个字符，起点按 `step` 个字符成块移动并对齐到句子边界。
pub fn split(before: &str, max_chars: usize, step: usize) -> Window<'_> {
    let start = window_start(before, max_chars, step);
    let text = &before[start..];
    let cut = partial_start(text);
    Window {
        prompt: &text[..cut],
        partial: &text[cut..],
        start,
    }
}

fn is_sentence_end(c: char) -> bool {
    matches!(c, '。' | '！' | '？' | '!' | '?' | '\n' | '；' | ';')
}

/// 窗口起点（字节）。
pub fn window_start(before: &str, max_chars: usize, step: usize) -> usize {
    let n = before.chars().count();
    if n <= max_chars || max_chars == 0 {
        return 0;
    }
    let step = step.clamp(1, max_chars);
    // 至少扔掉 n - max 个字，向上取整到步长：同一块里起点不动
    let drop = (n - max_chars).div_ceil(step) * step;
    let mut chars = before.char_indices().skip(drop.min(n)).peekable();
    let anchor = chars.peek().map(|(i, _)| *i).unwrap_or(before.len());
    // 往后找最近的句子边界（最多看 step 个字），找到就从边界后面开始
    for (i, c) in before[anchor..].char_indices().take(step) {
        if is_sentence_end(c) {
            let after = anchor + i + c.len_utf8();
            let rest = &before[after..];
            return after + (rest.len() - rest.trim_start().len());
        }
    }
    // 没有句子边界：至少不从英文单词中间开始
    let rest = &before[anchor..];
    match rest.find(|c: char| c.is_whitespace() || !c.is_ascii()) {
        Some(0) | None => anchor,
        Some(i) if rest[..i].chars().all(|c| c.is_ascii_alphanumeric()) => {
            let r = &rest[i..];
            anchor + i + (r.len() - r.trim_start().len())
        }
        Some(_) => anchor,
    }
}

/// 结尾「没打完的部分」的起点：末尾的空白，或者末尾的英文单词（连同它前面的空白）。
/// 提示词不能以空格结尾（BPE 分词时空格属于下一个词），没打完的单词也不能交给模型硬接。
fn partial_start(text: &str) -> usize {
    let trimmed = text.trim_end();
    if trimmed.is_empty() {
        return 0;
    }
    if trimmed.len() < text.len() {
        // 以空白结尾：空白是「没打完的部分」
        return trimmed.len();
    }
    // 末尾的英文单词：字母、数字、连字符、下划线，至少有一个字母、以字母或数字结尾，最长 30 个字符
    let Some(ws) = trimmed
        .char_indices()
        .rev()
        .take_while(|(_, c)| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
        .last()
        .map(|(i, _)| i)
    else {
        return trimmed.len();
    };
    let word = &trimmed[ws..];
    let head = trimmed[..ws].trim_end();
    if head.is_empty()
        || word.len() > 30
        || !word.chars().any(|c| c.is_ascii_alphabetic())
        || !word.ends_with(|c: char| c.is_ascii_alphanumeric())
    {
        // 整段只有这一个词（没有前文可依），或者不像没打完的单词：原样交给模型
        return trimmed.len();
    }
    // 单词前面的空白也拆出来
    head.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_text_is_taken_whole() {
        let w = split("附件是本月的工作总结，请您", 400, 100);
        assert_eq!(w.start, 0);
        assert_eq!(w.prompt, "附件是本月的工作总结，请您");
        assert_eq!(w.partial, "");
    }

    #[test]
    fn the_start_moves_in_blocks_and_snaps_to_a_sentence() {
        let text = "第一句话。".repeat(98); // 490 字
        let a = window_start(&text, 200, 50);
        let mut more = text.clone();
        more.push_str("接着");
        let b = window_start(&more, 200, 50);
        // 多打两个字，起点不变（前缀缓存命中）
        assert_eq!(a, b);
        assert!(text[..a].ends_with('。'));
        assert!(text[a..].chars().count() <= 200);
        // 打到跨过一个步长，起点才后移
        let far = format!("{text}{}", "字".repeat(60));
        assert!(window_start(&far, 200, 50) > a);
    }

    #[test]
    fn without_sentence_ends_it_does_not_start_inside_a_word() {
        let text = "word ".repeat(100);
        let s = window_start(&text, 50, 10);
        assert!(text[s..].starts_with("word"));
        assert!(text[..s].ends_with(' '));
    }

    #[test]
    fn a_half_typed_word_is_split_off_with_its_space() {
        let w = split("我在用 Cur", 400, 100);
        assert_eq!((w.prompt, w.partial), ("我在用", " Cur"));
        let w = split("我在用Cur", 400, 100);
        assert_eq!((w.prompt, w.partial), ("我在用", "Cur"));
        let w = split("Let me check the docu", 400, 100);
        assert_eq!((w.prompt, w.partial), ("Let me check the", " docu"));
    }

    #[test]
    fn trailing_spaces_go_into_the_partial() {
        let w = split("Hi team, ", 400, 100);
        assert_eq!((w.prompt, w.partial), ("Hi team,", " "));
        let w = split("这个 dashboard ", 400, 100);
        assert_eq!((w.prompt, w.partial), ("这个 dashboard", " "));
    }

    #[test]
    fn chinese_and_numbers_are_not_partial_words() {
        let w = split("评测结果出来了，1.7B 的 MER 是", 400, 100);
        assert_eq!(w.partial, "");
        let w = split("会议定在 3", 400, 100);
        assert_eq!(w.partial, "");
        let w = split("今天", 400, 100);
        assert_eq!(w.partial, "");
    }

    #[test]
    fn a_lone_word_is_left_for_the_model() {
        let w = split("Hello", 400, 100);
        assert_eq!((w.prompt, w.partial), ("Hello", ""));
        let w = split("   ", 400, 100);
        assert_eq!(w.prompt, "");
    }
}
