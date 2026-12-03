//! 读音：汉字的无声调音节（多音字给出全部读音）、声调，以及近音（模糊音）归一。
//!
//! 规则见 docs/m2.md「拼音匹配的规则」：
//! - 声调不参与「是否同音」，只参与排序（识别错字常常声调不同：推理 → 推力，电脑 → 电闹）。
//! - 多音字：两个字的读音集合有交集就算同音。
//! - 近音默认 6 组：z/zh、c/ch、s/sh、n/l、en/eng、in/ing。

use pinyin::ToPinyinMulti;

/// 一个读音：无声调音节和声调（1～4，轻声 0）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Syllable {
    pub base: &'static str,
    pub tone: u8,
}

/// 一个字的全部读音（多音字有几个）。不是汉字或没有读音数据时为空。
pub fn readings(c: char) -> Vec<Syllable> {
    let Some(multi) = c.to_pinyin_multi() else {
        return Vec::new();
    };
    let mut out: Vec<Syllable> = Vec::with_capacity(multi.count());
    for p in multi {
        let numbered = p.with_tone_num_end();
        let tone = numbered
            .chars()
            .last()
            .and_then(|d| d.to_digit(10))
            .unwrap_or(0) as u8;
        let s = Syllable {
            base: p.plain(),
            tone,
        };
        if !out.contains(&s) {
            out.push(s);
        }
    }
    out
}

/// 近音归一：把容易混的声母、韵母换成同一个写法。
pub fn fuzzy(base: &str) -> String {
    let mut s = base.to_string();
    for (from, to) in [("zh", "z"), ("ch", "c"), ("sh", "s")] {
        if let Some(rest) = s.strip_prefix(from) {
            s = format!("{to}{rest}");
            break;
        }
    }
    if let Some(rest) = s.strip_prefix('n') {
        // 不碰「ng」这种没有声母的叹词
        if !rest.starts_with('g') || rest.len() > 1 {
            s = format!("l{rest}");
        }
    }
    if let Some(stem) = s.strip_suffix("ing") {
        s = format!("{stem}in");
    } else if let Some(stem) = s.strip_suffix("eng") {
        s = format!("{stem}en");
    }
    s
}

/// 一段文字的无声调拼音（多音字取第一个读音），空格分隔；英文和数字原样（小写）。只用于显示和搜索。
pub fn display(text: &str) -> String {
    let mut parts: Vec<String> = Vec::new();
    let mut latin = String::new();
    let flush = |latin: &mut String, parts: &mut Vec<String>| {
        if !latin.is_empty() {
            parts.push(latin.to_lowercase());
            latin.clear();
        }
    };
    for c in text.chars() {
        if let Some(r) = readings(c).first() {
            flush(&mut latin, &mut parts);
            parts.push(r.base.to_string());
        } else if c.is_ascii_alphanumeric() {
            latin.push(c);
        } else {
            flush(&mut latin, &mut parts);
        }
    }
    flush(&mut latin, &mut parts);
    parts.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn polyphones_have_every_reading() {
        let hui: Vec<_> = readings('会').iter().map(|s| s.base).collect();
        assert!(hui.contains(&"hui") && hui.contains(&"kuai"));
        assert_eq!(
            readings('话'),
            vec![Syllable {
                base: "hua",
                tone: 4
            }]
        );
        assert!(readings('a').is_empty());
    }

    #[test]
    fn fuzzy_merges_the_common_pairs() {
        assert_eq!(fuzzy("zhi"), fuzzy("zi"));
        assert_eq!(fuzzy("chang"), fuzzy("cang"));
        assert_eq!(fuzzy("shi"), fuzzy("si"));
        assert_eq!(fuzzy("nan"), fuzzy("lan"));
        assert_eq!(fuzzy("xing"), fuzzy("xin"));
        assert_eq!(fuzzy("zheng"), fuzzy("zen"));
        assert_ne!(fuzzy("hua"), fuzzy("fa"));
        assert_ne!(fuzzy("an"), fuzzy("ang"));
    }

    #[test]
    fn display_pinyin() {
        assert_eq!(display("会话"), "hui hua");
        assert_eq!(display("GPU 服务器"), "gpu fu wu qi");
    }
}
