//! 长文分段：按段落、再按句子切成不超过上限的几段，逐段翻译后按原来的分隔拼回去。

/// 一段要翻译的文字和它后面原来的分隔（换行、空行）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Piece {
    pub text: String,
    /// 这段后面原来的空白（拼回去时原样放回）
    pub sep: String,
}

fn char_len(s: &str) -> usize {
    s.chars().count()
}

/// 句子结束的位置（标点之后，含紧跟的引号、括号）。
fn sentence_ends(s: &str) -> Vec<usize> {
    let mut ends = Vec::new();
    let mut chars = s.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        let stop = matches!(c, '。' | '！' | '？' | '!' | '?' | '；' | ';')
            || (c == '.' && chars.peek().is_none_or(|(_, n)| n.is_whitespace()));
        if stop {
            let mut end = i + c.len_utf8();
            while let Some(&(j, n)) = chars.peek() {
                if matches!(n, '”' | '’' | '"' | '\'' | '）' | ')' | '」' | '』') {
                    end = j + n.len_utf8();
                    chars.next();
                } else {
                    break;
                }
            }
            ends.push(end);
        }
    }
    ends
}

/// 把一段（不含换行）切成不超过 `max` 个字的几块：先按句子切，一句就超过上限的硬切，再把句子装满每块。
fn split_paragraph(p: &str, max: usize) -> Vec<String> {
    if char_len(p) <= max {
        return vec![p.to_string()];
    }
    let mut sentences: Vec<&str> = Vec::new();
    let mut start = 0;
    for e in sentence_ends(p) {
        sentences.push(&p[start..e]);
        start = e;
    }
    if start < p.len() {
        sentences.push(&p[start..]);
    }
    let mut units: Vec<&str> = Vec::new();
    for s in sentences {
        let mut r = s;
        while char_len(r) > max {
            let cut = r.char_indices().nth(max).map_or(r.len(), |(i, _)| i);
            units.push(&r[..cut]);
            r = &r[cut..];
        }
        if !r.is_empty() {
            units.push(r);
        }
    }
    let mut out: Vec<String> = Vec::new();
    for u in units {
        if let Some(last) = out.last_mut() {
            if char_len(last) + char_len(u) <= max {
                last.push_str(u);
                continue;
            }
        }
        out.push(u.to_string());
    }
    out
}

/// 切分。`max` 是每段最多多少个字；不超过的整段返回一块。拼接 `text + sep` 等于原文。
pub fn split(text: &str, max: usize) -> Vec<Piece> {
    let max = max.max(1);
    if char_len(text) <= max {
        return vec![Piece {
            text: text.to_string(),
            sep: String::new(),
        }];
    }
    // 先按换行切出段落，记下每段后面的换行
    let mut paras: Vec<(String, String)> = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        match rest.find('\n') {
            Some(i) => {
                let line = &rest[..i];
                let after = &rest[i..];
                let sep_len = after.len() - after.trim_start_matches(['\n', '\r', ' ', '\t']).len();
                paras.push((line.to_string(), after[..sep_len].to_string()));
                rest = &after[sep_len..];
            }
            None => {
                paras.push((rest.to_string(), String::new()));
                rest = "";
            }
        }
    }
    // 太长的段落切成句子块（块之间没有分隔，原文里句子是连着的）
    let mut blocks: Vec<(String, String)> = Vec::new();
    for (p, sep) in paras {
        let parts = split_paragraph(&p, max);
        let n = parts.len();
        for (i, part) in parts.into_iter().enumerate() {
            blocks.push((
                part,
                if i + 1 == n {
                    sep.clone()
                } else {
                    String::new()
                },
            ));
        }
    }
    // 小块合并到不超过上限
    let mut out: Vec<Piece> = Vec::new();
    for (b, sep) in blocks {
        if let Some(last) = out.last_mut() {
            let merged = char_len(&last.text) + char_len(&last.sep) + char_len(&b);
            if merged <= max {
                last.text.push_str(&last.sep);
                last.text.push_str(&b);
                last.sep = sep;
                continue;
            }
        }
        out.push(Piece { text: b, sep });
    }
    out
}

/// 把逐段的译文按原来的分隔拼回去。中文、日文的句子块之间不加空格，其他语言补一个空格。
pub fn join(pieces: &[Piece], translations: &[String], cjk_target: bool) -> String {
    let mut out = String::new();
    for (i, (p, t)) in pieces.iter().zip(translations).enumerate() {
        out.push_str(t.trim());
        if !p.sep.is_empty() {
            out.push_str(&p.sep);
        } else if i + 1 < pieces.len() && !cjk_target {
            out.push(' ');
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rebuild(pieces: &[Piece]) -> String {
        pieces
            .iter()
            .map(|p| format!("{}{}", p.text, p.sep))
            .collect()
    }

    #[test]
    fn short_text_is_one_piece() {
        let p = split("你好。\n世界。", 100);
        assert_eq!(p.len(), 1);
        assert_eq!(rebuild(&p), "你好。\n世界。");
    }

    #[test]
    fn splits_at_paragraphs_then_sentences() {
        let para = "第一句话。第二句话！第三句话？";
        let text = format!("{para}\n\n{para}{para}\n结尾");
        let pieces = split(&text, 16);
        assert_eq!(rebuild(&pieces), text);
        assert!(
            pieces.iter().all(|p| p.text.chars().count() <= 16),
            "{pieces:?}"
        );
        assert_eq!(pieces[0].text, para);
        assert_eq!(pieces[0].sep, "\n\n");
    }

    #[test]
    fn hard_cuts_a_sentence_that_is_too_long() {
        let text = "啊".repeat(25) + "。后面";
        let pieces = split(&text, 10);
        assert_eq!(rebuild(&pieces), text);
        assert!(pieces.iter().all(|p| p.text.chars().count() <= 10));
    }

    #[test]
    fn english_sentences_split_on_periods() {
        let text = "One two. Three four. Five six. Seven eight.";
        let pieces = split(text, 20);
        assert_eq!(rebuild(&pieces), text);
        assert!(pieces.len() >= 2);
    }

    #[test]
    fn joins_with_the_original_separators() {
        let pieces = vec![
            Piece {
                text: "a".into(),
                sep: String::new(),
            },
            Piece {
                text: "b".into(),
                sep: "\n\n".into(),
            },
            Piece {
                text: "c".into(),
                sep: String::new(),
            },
        ];
        let t = vec!["A.".to_string(), "B.".to_string(), "C.".to_string()];
        assert_eq!(join(&pieces, &t, false), "A. B.\n\nC.");
        assert_eq!(join(&pieces, &t, true), "A.B.\n\nC.");
    }
}
