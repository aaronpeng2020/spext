//! 「一次接受一个词」的切分。
//!
//! 中文用 jieba（spext-core 里已经有、用裁过的词典，不增加体积；见 docs/m3.md「按词接受」为什么不用
//! `icu_segmenter`），个人词库里的词整个算一个（不会把「灰字联想」「Qwen3-ASR」拆开）。
//! 英文按词，词前面的空格跟着这个词（接受「 world」）；标点跟着前一个词。

use crate::text::is_cjk;

/// 切成一个个可以单独接受的片段，首尾相接正好是 `text`。`terms` 是个人词库里的词。
pub fn split_words(text: &str, terms: &[String]) -> Vec<String> {
    let mut tokens: Vec<&str> = Vec::new();
    let mut gap_start = 0;
    let mut i = 0;
    while i < text.len() {
        let rest = &text[i..];
        let hit = terms
            .iter()
            .filter(|t| !t.is_empty() && rest.starts_with(t.as_str()))
            .map(|t| t.len())
            .max();
        if let Some(len) = hit {
            if gap_start < i {
                tokens.extend(super::clean::segment(&text[gap_start..i]));
            }
            tokens.push(&text[i..i + len]);
            i += len;
            gap_start = i;
        } else {
            i += rest.chars().next().map(char::len_utf8).unwrap_or(1);
        }
    }
    if gap_start < text.len() {
        tokens.extend(super::clean::segment(&text[gap_start..]));
    }

    let mut out: Vec<String> = Vec::new();
    let mut pending = String::new();
    for t in tokens {
        if t.chars().all(char::is_whitespace) {
            pending.push_str(t);
        } else if !t.chars().any(|c| c.is_alphanumeric() || is_cjk(c)) {
            // 标点：跟着前一个词
            match out.last_mut() {
                Some(last) if pending.is_empty() => last.push_str(t),
                _ => {
                    pending.push_str(t);
                    out.push(std::mem::take(&mut pending));
                }
            }
        } else {
            pending.push_str(t);
            out.push(std::mem::take(&mut pending));
        }
    }
    if !pending.is_empty() {
        match out.last_mut() {
            Some(last) => last.push_str(&pending),
            None => out.push(pending),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn join(v: &[String]) -> String {
        v.concat()
    }

    #[test]
    fn chinese_is_split_into_words_with_punctuation_attached() {
        let text = "审阅，如有问题，请指正。";
        let w = split_words(text, &[]);
        assert_eq!(join(&w), text);
        assert_eq!(w.first().map(String::as_str), Some("审阅，"));
        assert!(w.last().unwrap().ends_with('。'));
        assert!(w.len() >= 4, "{w:?}");
    }

    #[test]
    fn english_words_carry_their_leading_space() {
        let text = " VS Code 好用很多，";
        let w = split_words(text, &[]);
        assert_eq!(join(&w), text);
        assert_eq!(&w[..2], &[" VS".to_string(), " Code".to_string()]);
    }

    #[test]
    fn personal_terms_stay_whole() {
        let terms = vec!["灰字联想".to_string(), "Qwen3-ASR".to_string()];
        let text = "灰字联想用 Qwen3-ASR 跑";
        let w = split_words(text, &terms);
        assert_eq!(join(&w), text);
        assert!(w.contains(&"灰字联想".to_string()), "{w:?}");
        assert!(w.contains(&" Qwen3-ASR".to_string()), "{w:?}");
    }

    #[test]
    fn empty_and_punctuation_only() {
        assert!(split_words("", &[]).is_empty());
        assert_eq!(split_words("。", &[]), vec!["。".to_string()]);
    }
}
