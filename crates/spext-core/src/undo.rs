//! 「粘贴原文」：把刚粘贴的校正结果换回未经 LLM 的规则层结果。
//!
//! 做法是退格删掉刚粘贴的那段、再粘贴原文。只删和原文不同的那一截：两段开头相同的部分留着，
//! 按键越少越不容易出错。按「字形」（grapheme）计数，一个汉字、一个 emoji 各按一次退格。

use unicode_segmentation::UnicodeSegmentation;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UndoPlan {
    /// 按几次退格。
    pub backspaces: usize,
    /// 退格后粘贴的文本；`None` 表示不用粘贴。粘贴时如果设置了「末尾加空格」，粘贴流程会自己再加上空格，
    /// 这里已经扣掉了。
    pub insert: Option<String>,
}

/// `pasted` 是刚才粘贴的文本，`original` 是要换回的文本，都不含「末尾加空格」加的那个空格；
/// `trailing_space` 表示粘贴时加了空格（两次粘贴都会加）。两段一样时返回 `None`。
pub fn plan(pasted: &str, original: &str, trailing_space: bool) -> Option<UndoPlan> {
    if pasted == original {
        return None;
    }
    let suffix = if trailing_space { " " } else { "" };
    let pasted_full = format!("{pasted}{suffix}");
    let original_full = format!("{original}{suffix}");
    let a: Vec<&str> = pasted_full.graphemes(true).collect();
    let b: Vec<&str> = original_full.graphemes(true).collect();
    let common = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let backspaces = a.len() - common;
    let rest: String = b[common..].concat();
    let insert = if rest.is_empty() {
        None
    } else if trailing_space {
        // rest 一定以那个空格结尾，粘贴流程会再加一次
        Some(rest[..rest.len() - 1].to_string())
    } else {
        Some(rest)
    };
    Some(UndoPlan { backspaces, insert })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identical_text_needs_nothing() {
        assert_eq!(plan("你好。", "你好。", false), None);
    }

    #[test]
    fn deletes_only_the_differing_tail() {
        assert_eq!(
            plan("我们后天开会。", "我们明天，不对，后天开会", false),
            Some(UndoPlan {
                backspaces: 5,
                insert: Some("明天，不对，后天开会".into()),
            })
        );
    }

    #[test]
    fn counts_graphemes_not_bytes() {
        let p = plan("好的👍🏽。", "好的", false).unwrap();
        assert_eq!(p.backspaces, 2);
        assert_eq!(p.insert, None);
    }

    #[test]
    fn trailing_space_is_left_to_the_paste() {
        // 粘贴的是「先别 push。 」，原文「你先 push 上去 」
        let p = plan("先别 push。", "你先 push 上去", true).unwrap();
        assert_eq!(p.backspaces, "先别 push。 ".chars().count());
        assert_eq!(p.insert.as_deref(), Some("你先 push 上去"));
        // 原文是粘贴内容的前缀：删掉多余的，空格由粘贴补回
        let p = plan("你好。", "你好", true).unwrap();
        assert_eq!(p.backspaces, 2);
        assert_eq!(p.insert.as_deref(), Some(""));
    }
}
