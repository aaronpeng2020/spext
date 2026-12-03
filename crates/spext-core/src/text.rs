//! 字符分类和计数，规则层和输出检查共用。

/// 中日文字（汉字、日文假名）。决定「中文语境」和中英文之间要不要加空格。
pub fn is_cjk(c: char) -> bool {
    matches!(c,
        '\u{4E00}'..='\u{9FFF}'   // 基本汉字
        | '\u{3400}'..='\u{4DBF}' // 扩展 A
        | '\u{F900}'..='\u{FAFF}' // 兼容汉字
        | '\u{20000}'..='\u{2EBEF}' // 扩展 B–F
        | '\u{3007}'              // 〇
        | '\u{3040}'..='\u{30FF}' // 假名
    )
}

/// 中文全角标点（不含引号、括号、书名号、省略号、破折号：它们不参与合并）。
pub fn is_cjk_stop(c: char) -> bool {
    matches!(c, '，' | '。' | '、' | '；' | '：' | '？' | '！')
}

/// 全角标点和符号，它们两边不留空格。
pub fn is_fullwidth_punct(c: char) -> bool {
    is_cjk_stop(c)
        || matches!(
            c,
            '（' | '）'
                | '「'
                | '」'
                | '『'
                | '』'
                | '《'
                | '》'
                | '〈'
                | '〉'
                | '【'
                | '】'
                | '“'
                | '”'
                | '‘'
                | '’'
                | '…'
                | '—'
                | '～'
        )
}

/// 「有内容」的字符：字母、数字、汉字。长度比较、改写程度都按它数，不算标点和空白。
pub fn is_content(c: char) -> bool {
    c.is_alphanumeric() || is_cjk(c)
}

/// 有内容的字符数。
pub fn content_len(s: &str) -> usize {
    s.chars().filter(|c| is_content(*c)).count()
}

/// 文本里的英文词（连续两个以上 ASCII 字母，可带数字、`.`、`+`、`#`、`-`，例如 `Node.js`、`C++`、`gpt-4o`），
/// 原样大小写。单个字母（「A 股」的 A）不算，`C++`、`C#` 算。
pub fn latin_words(s: &str) -> Vec<&str> {
    fn keep(w: &str) -> Option<&str> {
        let w = w.trim_matches(|c: char| matches!(c, '.' | '-' | '_'));
        let letters = w.chars().filter(|c| c.is_ascii_alphabetic()).count();
        (letters >= 2 || (letters == 1 && w.contains(['+', '#']))).then_some(w)
    }
    let is_word_char =
        |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '+' | '#' | '-' | '_');
    let mut words = Vec::new();
    let mut start: Option<usize> = None;
    for (i, c) in s.char_indices() {
        if is_word_char(c) {
            start.get_or_insert(i);
        } else if let Some(from) = start.take() {
            words.extend(keep(&s[from..i]));
        }
    }
    if let Some(from) = start {
        words.extend(keep(&s[from..]));
    }
    words
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_characters() {
        assert!(is_cjk('中'));
        assert!(is_cjk('の'));
        assert!(!is_cjk('A'));
        assert!(!is_cjk('，'));
        assert!(is_cjk_stop('，'));
        assert!(is_fullwidth_punct('“'));
        assert_eq!(content_len("我用 Python，3 次。"), 10);
    }

    #[test]
    fn finds_latin_words() {
        assert_eq!(
            latin_words("用Node.js和C++写，再跑 gpt-4o。A 股"),
            vec!["Node.js", "C++", "gpt-4o"]
        );
        assert_eq!(latin_words("版本 2.0.1"), Vec::<&str>::new());
        assert_eq!(latin_words("看一下 log."), vec!["log"]);
    }
}
