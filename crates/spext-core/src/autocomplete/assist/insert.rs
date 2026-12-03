//! 写入：选写入方式、写完后校验。
//!
//! 两种方式（原型文档 2.4）：合成 Unicode 按键（不碰剪贴板），或者临时借用剪贴板粘贴。中日韩输入法激活时，
//! 合成的 Unicode 按键可能被输入法截住（Cotabby 的经验，Windows 上 TSF 也一样），改走粘贴。
//!
//! 校验：写完后再读光标前的文字。新前文 = 旧前文 + 联想 → 成功；只多了联想的前一截 → 被吞了一部分，
//! 调用方用退格删掉这一截（只删我们写的、数得出来的字）；别的情况（没变化、用户同时在打字）什么都不动。
//! 失败不重试。

use serde::{Deserialize, Serialize};

/// 写入方式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InsertMethod {
    /// 合成 Unicode 按键
    Keys,
    /// 临时借用剪贴板粘贴（之后放回原来的内容）
    Paste,
}

impl InsertMethod {
    pub fn code(self) -> &'static str {
        match self {
            Self::Keys => "keys",
            Self::Paste => "paste",
        }
    }
}

/// 选写入方式：中日韩输入法激活时、或者这个应用在「强制粘贴」名单里时粘贴；否则合成按键。
pub fn choose(ime_cjk: bool, app_id: &str, paste_apps: &[String]) -> InsertMethod {
    let forced = !app_id.is_empty()
        && paste_apps
            .iter()
            .any(|a| a.trim().eq_ignore_ascii_case(app_id.trim()));
    if ime_cjk || forced {
        InsertMethod::Paste
    } else {
        InsertMethod::Keys
    }
}

/// 写完后读到的结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case", tag = "kind", content = "chars")]
pub enum Verify {
    /// 整段都写进去了
    Ok,
    /// 只写进去了前面这么多个字（Unicode 标量）
    Partial(usize),
    /// 还没变化（可能应用还没处理完，调用方再等一会儿再读）
    Unchanged,
    /// 变成了别的（用户同时在打字、光标被移走）
    Changed,
}

impl Verify {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Partial(_) => "partial",
            Self::Unchanged => "unchanged",
            Self::Changed => "changed",
        }
    }
}

/// 比较写入前后的光标前文字。两边都可能只是末尾一段（读的时候截过），所以按「重叠」比。
pub fn verify(old_before: &str, new_before: &str, text: &str) -> Verify {
    if text.is_empty() {
        return Verify::Ok;
    }
    // 先看有没有变：「aaa」后面写「a」时，按末尾比会误判成功
    if new_before == old_before {
        return Verify::Unchanged;
    }
    let expected = format!("{old_before}{text}");
    if tail_eq(&expected, new_before) {
        return Verify::Ok;
    }
    if tail_eq(old_before, new_before) {
        return Verify::Unchanged;
    }
    // 写进去了前一截：新前文 = 旧前文 + text 的前 k 个字（k ≥ 1）
    let chars: Vec<char> = text.chars().collect();
    for k in (1..chars.len()).rev() {
        let head: String = chars[..k].iter().collect();
        if tail_eq(&format!("{old_before}{head}"), new_before) {
            return Verify::Partial(k);
        }
    }
    Verify::Changed
}

/// 两段文字「末尾对得上」：短的那段是长的那段的后缀（读到的前文可能被截过开头）。
/// 两边都非空才算；一边是空的时候只有另一边也是空的才相等。
fn tail_eq(a: &str, b: &str) -> bool {
    if a.is_empty() || b.is_empty() {
        return a == b;
    }
    if a.len() >= b.len() {
        a.ends_with(b)
    } else {
        b.ends_with(a)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn method_choice() {
        assert_eq!(choose(false, "com.apple.Notes", &[]), InsertMethod::Keys);
        assert_eq!(choose(true, "com.apple.Notes", &[]), InsertMethod::Paste);
        let forced = vec!["com.tinyspeck.slackmacgap".to_string()];
        assert_eq!(
            choose(false, "com.tinyspeck.SlackMacGap", &forced),
            InsertMethod::Paste
        );
        assert_eq!(choose(false, "", &["".into()]), InsertMethod::Keys);
    }

    #[test]
    fn verification() {
        assert_eq!(verify("今天天气", "今天天气很好", "很好"), Verify::Ok);
        assert_eq!(verify("今天天气", "今天天气", "很好"), Verify::Unchanged);
        assert_eq!(verify("今天天气", "今天天气很", "很好"), Verify::Partial(1));
        assert_eq!(verify("今天天气", "今天天", "很好"), Verify::Changed);
        assert_eq!(verify("今天天气", "今天天气很糟", "很好"), Verify::Changed);
        assert_eq!(verify("abc", "anything", ""), Verify::Ok);
        assert_eq!(verify("aaa", "aaa", "a"), Verify::Unchanged);
    }

    #[test]
    fn verification_with_truncated_reads() {
        // 读的时候只取了末尾一段：写入前读到「天天气」，写入后读到「天气很好」
        assert_eq!(verify("天天气", "天气很好", "很好"), Verify::Ok);
        // 写入前读到的更长：新读到的只有最后 3 个字
        assert_eq!(verify("今天的天气", "气很好", "很好"), Verify::Ok);
        // 空输入框里写
        assert_eq!(verify("", "你好", "你好"), Verify::Ok);
        assert_eq!(verify("", "", "你好"), Verify::Unchanged);
        assert_eq!(verify("", "你", "你好"), Verify::Partial(1));
    }

    #[test]
    fn english_partial() {
        assert_eq!(
            verify("I will ", "I will review", "review it"),
            Verify::Partial(6)
        );
    }
}
