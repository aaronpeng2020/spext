//! 续写的提示词：个人化提示（可以没有）+ 窗口里的前文。基座模型直接接着往下写，不套聊天模板。
//!
//! 写法和阶段 0 评测的一样（`eval/autocomplete/run.py` 的 `rag_header`），数字才能对比。

use super::retrieve::Personal;

/// 个人化提示。没有相关内容时是空串（等于不加个人数据）。
///
/// ```text
/// 我常用的词：SPEXT、飞书
/// 我最近写过的话：
/// 周会改到周四上午十点，在飞书上开
///
/// ```
pub fn header(p: &Personal) -> String {
    if p.history.is_empty() && p.terms.is_empty() {
        return String::new();
    }
    let mut out = String::new();
    if !p.terms.is_empty() {
        out.push_str("我常用的词：");
        out.push_str(&p.terms.join("、"));
        out.push('\n');
    }
    if !p.history.is_empty() {
        out.push_str("我最近写过的话：\n");
        for h in &p.history {
            out.push_str(h);
            out.push('\n');
        }
    }
    out.push('\n');
    out
}

/// 完整的提示词。
pub fn build(header: &str, window_prompt: &str) -> String {
    format!("{header}{window_prompt}")
}

/// 只允许以 `partial` 开头的续写（llama-server 的 GBNF 语法）：用户打了一半的单词，大小写和用户打的一样。
/// 后面接任意不含换行的文字。`partial` 为空时返回 `None`（不加约束）。
///
/// 试过不区分大小写：模型会挑大小写混杂的 token 凑出这半个词（「SenseVoice」→「SENSEVOIcE」），
/// 后面的续写跟着学（docs/m3.md「实现时的调整」）。
pub fn partial_grammar(partial: &str) -> Option<String> {
    if partial.is_empty() {
        return None;
    }
    let mut lit = String::new();
    for c in partial.chars() {
        match c {
            '"' => lit.push_str("\\\""),
            '\\' => lit.push_str("\\\\"),
            '\t' => lit.push_str("\\t"),
            c => lit.push(c),
        }
    }
    Some(format!("root ::= \"{lit}\" [^\\n]*"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_matches_the_phase0_format() {
        let p = Personal {
            history: vec!["周会改到周四上午十点，在飞书上开".into()],
            terms: vec!["飞书".into()],
        };
        assert_eq!(
            header(&p),
            "我常用的词：飞书\n我最近写过的话：\n周会改到周四上午十点，在飞书上开\n\n"
        );
        assert_eq!(header(&Personal::default()), "");
        let only_terms = Personal {
            history: vec![],
            terms: vec!["Qwen3-ASR".into()],
        };
        assert_eq!(header(&only_terms), "我常用的词：Qwen3-ASR\n\n");
        assert_eq!(build("H\n\n", "前文"), "H\n\n前文");
    }

    #[test]
    fn grammar_for_a_half_typed_word() {
        assert_eq!(partial_grammar(""), None);
        assert_eq!(partial_grammar(" Cu").unwrap(), "root ::= \" Cu\" [^\\n]*");
        assert_eq!(
            partial_grammar("a\"b").unwrap(),
            "root ::= \"a\\\"b\" [^\\n]*"
        );
    }
}
