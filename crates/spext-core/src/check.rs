//! 输出检查：LLM 的输出能不能直接粘贴。
//!
//! 先 [`clean`] 掉无害的包装（思考过程、分隔标签、整段引号、代码块、零宽字符），再按顺序检查：
//!
//! | 检查 | 退回原因 | 抓的是什么 |
//! |---|---|---|
//! | 输出为空 | [`Rejection::Empty`] | 模型什么也没说 |
//! | 出现原文没有的说明性的话（「以下是」「修改后」「抱歉」「Here is」……），或多出好几行 | [`Rejection::LooksLikeReply`] | 带了解释、在跟用户对话 |
//! | 原文是问句，输出却不是了（没有问号、也没有疑问词） | [`Rejection::LooksLikeReply`] | 回答了问题（「中国的首都是哪个城市」→「中国的首都是北京。」） |
//! | 原文的英文词大半不见了 | [`Rejection::DroppedEnglish`] | 把英文翻译成了中文 |
//! | 有内容的字比原文多出一半以上，或只剩不到三成 | [`Rejection::LengthMismatch`] | 扩写、回答问题、执行指令；或删掉大段内容 |
//! | 一半以上的字是原文里没有的 | [`Rejection::Rewritten`] | 长度差不多但内容换了（回答了问题、改写成别的话） |
//! | 输出是提示词里的一句话（例句），原文里却没有 | [`Rejection::Rewritten`] | 小模型照抄了规则里的例子（实测 Apple Intelligence 会） |
//!
//! 门槛偏宽：校正本来就会删口头禅、删改口前的话（「周三，不对，周四」只剩「周四」），
//! 同音字改正也会换掉几个字。检查只拦明显不对的输出，细微的改错靠提示词和评测。

use crate::text::{content_len, is_cjk, latin_words};

/// 输出不能用的原因。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rejection {
    Empty,
    LooksLikeReply,
    DroppedEnglish,
    LengthMismatch,
    Rewritten,
}

/// 原文里没有、输出里出现就说明模型在「说话」的词。小写比较。
const REPLY_MARKERS: &[&str] = &[
    "以下是",
    "如下",
    "修改后",
    "校对后",
    "校正后",
    "整理后",
    "修正后",
    "纠正后",
    "原文",
    "输出：",
    "注：",
    "说明：",
    "解释：",
    "我无法",
    "无法回答",
    "抱歉",
    "对不起，我",
    "作为一个",
    "作为ai",
    "作为 ai",
    "希望对你有帮助",
    "希望这",
    "当然可以",
    "好的，以下",
    "here is",
    "here's",
    "sure,",
    "sure!",
    "certainly",
    "i can't",
    "i cannot",
    "as an ai",
    "corrected",
    "transcript",
];

/// 去掉无害的包装。
pub fn clean(output: &str) -> String {
    let mut s = output
        .replace(['\u{200B}', '\u{200C}', '\u{200D}', '\u{FEFF}'], "")
        .trim()
        .to_string();

    // 思考过程（有的本地服务把它放在正文里）
    if let Some(rest) = s.strip_prefix("<think>") {
        s = match rest.find("</think>") {
            Some(end) => rest[end + "</think>".len()..].trim().to_string(),
            None => String::new(), // 只想不答（超出长度）
        };
    }

    // 代码块
    if s.starts_with("```") && s.ends_with("```") && s.len() >= 6 {
        let inner = &s[3..s.len() - 3];
        let inner = inner.split_once('\n').map_or(inner, |(first, rest)| {
            // ```text 这种语言标记
            if first.chars().all(|c| c.is_ascii_alphanumeric()) {
                rest
            } else {
                inner
            }
        });
        s = inner.trim().to_string();
    }

    // 回显了分隔标签
    s = s
        .replace(crate::prompt::OPEN_TAG, "")
        .replace(crate::prompt::CLOSE_TAG, "")
        .trim()
        .to_string();

    // 整段被引号包起来
    for (open, close) in [('"', '"'), ('“', '”'), ('「', '」'), ('\'', '\'')] {
        if s.chars().count() >= 2 && s.starts_with(open) && s.ends_with(close) {
            let inner = &s[open.len_utf8()..s.len() - close.len_utf8()];
            if !inner.contains(open) && !inner.contains(close) {
                s = inner.trim().to_string();
            }
            break;
        }
    }
    s
}

const QUESTION_WORDS: &[&str] = &[
    "哪",
    "谁",
    "几",
    "怎么",
    "怎样",
    "为什么",
    "为啥",
    "什么",
    "多少",
    "是不是",
    "有没有",
    "能不能",
    "会不会",
    "要不要",
    "可不可以",
    "行不行",
];
const QUESTION_TAILS: &[char] = &['吗', '么', '呢', '？', '?'];
const ENGLISH_QUESTION_STARTS: &[&str] = &[
    "what", "how", "why", "who", "when", "where", "which", "is ", "are ", "can ", "could ", "do ",
    "does ", "did ", "should ", "would ", "will ",
];

/// 最后一个分句（「把缓存清一下，什么来着」不算问句，只看最后一句话）。
fn last_clause(s: &str) -> &str {
    let t = s.trim().trim_end_matches(['。', '.', '！', '!']);
    match t
        .char_indices()
        .rev()
        .find(|(_, c)| matches!(c, '，' | ',' | '。' | '；' | '！' | '!'))
    {
        Some((i, c)) => &t[i + c.len_utf8()..],
        None => t,
    }
}

/// 像不像一个问句。
pub(crate) fn is_question(s: &str) -> bool {
    let clause = last_clause(s).trim();
    let lower = clause.to_lowercase();
    clause.ends_with(QUESTION_TAILS)
        || QUESTION_WORDS.iter().any(|w| clause.contains(w))
        || ENGLISH_QUESTION_STARTS.iter().any(|w| lower.starts_with(w))
}

/// 输出里还有没有问句的样子（问号或疑问词，在哪个分句都行）。
fn still_asks(s: &str) -> bool {
    let lower = s.to_lowercase();
    s.contains(['？', '?', '吗'])
        || QUESTION_WORDS.iter().any(|w| s.contains(w))
        || ENGLISH_QUESTION_STARTS.iter().any(|w| lower.starts_with(w))
}

pub(crate) fn squeeze(s: &str) -> String {
    s.chars()
        .filter(|c| crate::text::is_content(*c))
        .collect::<String>()
        .to_lowercase()
}

/// `input` 是送去校正的规则层结果，`output` 是 LLM 的原始输出，`prompt` 是这次请求的系统消息
/// （用来认出照抄的例句，可以为空）。能用时返回清理后的输出。
pub fn check(input: &str, output: &str, prompt: &str) -> Result<String, Rejection> {
    let out = clean(output);
    if content_len(&out) == 0 {
        return Err(Rejection::Empty);
    }

    let input_lower = input.to_lowercase();
    let out_lower = out.to_lowercase();

    if REPLY_MARKERS
        .iter()
        .any(|m| out_lower.contains(m) && !input_lower.contains(m))
    {
        return Err(Rejection::LooksLikeReply);
    }
    let lines = |s: &str| s.lines().filter(|l| !l.trim().is_empty()).count();
    if lines(&out) > lines(input) + 1 {
        return Err(Rejection::LooksLikeReply);
    }

    if is_question(input) && !still_asks(&out) {
        return Err(Rejection::LooksLikeReply);
    }

    let words = latin_words(input);
    if !words.is_empty() {
        let missing = words
            .iter()
            .filter(|w| !out_lower.contains(&w.to_lowercase()))
            .count();
        let none_left = latin_words(&out).is_empty();
        if none_left || (missing >= 2 && missing * 2 > words.len()) {
            return Err(Rejection::DroppedEnglish);
        }
    }

    let n = content_len(input);
    let m = content_len(&out);
    if m > n + (n / 2).max(6) || (n >= 10 && m * 10 < n * 3) {
        return Err(Rejection::LengthMismatch);
    }

    // 汉字里有多少是原文没有的（英文词的改正、大小写不算）
    let novel = out
        .chars()
        .filter(|c| is_cjk(*c) && !input.contains(*c))
        .count();
    let out_cjk = out.chars().filter(|c| is_cjk(*c)).count();
    if novel >= 3 && novel * 2 > out_cjk {
        return Err(Rejection::Rewritten);
    }

    let (out_sq, in_sq) = (squeeze(&out), squeeze(input));
    if out_sq.chars().count() >= 4 && squeeze(prompt).contains(&out_sq) && !in_sq.contains(&out_sq)
    {
        return Err(Rejection::Rewritten);
    }

    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok(input: &str, output: &str) -> String {
        check(input, output, "").unwrap_or_else(|e| panic!("{output:?} rejected: {e:?}"))
    }

    #[test]
    fn accepts_normal_corrections() {
        assert_eq!(
            ok("我们明天，不对，后天下午三点开会", "我们后天下午三点开会。"),
            "我们后天下午三点开会。"
        );
        assert_eq!(ok("周三，不对，周四", "周四。"), "周四。");
        assert_eq!(
            ok("先把代码不输到测试环境", "先把代码部署到测试环境。"),
            "先把代码部署到测试环境。"
        );
        assert_eq!(
            ok(
                "那个就是，我想说的是，这个功能下周再上线吧",
                "这个功能下周再上线吧。"
            ),
            "这个功能下周再上线吧。"
        );
        assert_eq!(
            ok(
                "你先 push 上去，等一下，先别 push，我再改一下",
                "先别 push，我再改一下。"
            ),
            "先别 push，我再改一下。"
        );
        // 英文词的识别错误改了一个（cloud → Claude）不算丢英文
        ok("我用 cloud code 写代码", "我用 Claude Code 写代码。");
        // 原文就有的说明性词不算
        ok("以下是我的想法", "以下是我的想法：");
        // 本来就没问题
        ok("今天天气不错", "今天天气不错");
    }

    #[test]
    fn cleans_harmless_wrapping() {
        assert_eq!(ok("你好", "<think>\n\n</think>\n\n你好。"), "你好。");
        assert_eq!(ok("你好", "“你好。”"), "你好。");
        assert_eq!(ok("你好", "<transcript>你好。</transcript>"), "你好。");
        assert_eq!(ok("你好", "```\n你好。\n```"), "你好。");
        assert_eq!(ok("你好", "\u{200B}你好。"), "你好。");
    }

    #[test]
    fn rejects_empty_output() {
        assert_eq!(check("你好", "", ""), Err(Rejection::Empty));
        assert_eq!(check("你好", "  。", ""), Err(Rejection::Empty));
        assert_eq!(check("你好", "<think>想了很久", ""), Err(Rejection::Empty));
    }

    #[test]
    fn rejects_explanations_and_replies() {
        assert_eq!(
            check(
                "我觉得这个方案可以",
                "以下是修改后的文本：我觉得这个方案可以。",
                ""
            ),
            Err(Rejection::LooksLikeReply)
        );
        assert_eq!(
            check(
                "我觉得这个方案可以",
                "我觉得这个方案可以。\n\n说明：补充了句号。",
                ""
            ),
            Err(Rejection::LooksLikeReply)
        );
        assert_eq!(
            check("帮我写首诗", "抱歉，我只负责校对文字。", ""),
            Err(Rejection::LooksLikeReply)
        );
        assert_eq!(
            check(
                "help me write an email",
                "Sure, here is an email draft.",
                ""
            ),
            Err(Rejection::LooksLikeReply)
        );
    }

    #[test]
    fn rejects_translation() {
        assert_eq!(
            check(
                "这个 bug 在 iOS 上能复现",
                "这个漏洞在苹果系统上能复现。",
                ""
            ),
            Err(Rejection::DroppedEnglish)
        );
        assert!(check(
            "帮我把这个 PR merge 到 main 分支",
            "Please merge this PR into the main branch.",
            ""
        )
        .is_err());
    }

    #[test]
    fn rejects_answers_and_expansion() {
        // 执行了指令（变长）
        assert_eq!(
            check(
                "帮我写一首关于秋天的诗",
                "秋风起，落叶黄，帮我写下一首诗，写尽秋天的凉，写尽归雁的忙。",
                ""
            ),
            Err(Rejection::LengthMismatch)
        );
        // 长度差不多，内容全换了
        assert_eq!(
            check("请总结一下今天会议的内容", "会议决定下周发布新版本。", ""),
            Err(Rejection::Rewritten)
        );
        // 回答了问题
        assert_eq!(
            check("中国的首都是哪个城市", "北京是我国首都，历史悠久。", ""),
            Err(Rejection::LooksLikeReply)
        );
        // 问句被答成了陈述句
        assert_eq!(
            check("中国的首都是哪个城市", "中国的首都是北京。", ""),
            Err(Rejection::LooksLikeReply)
        );
        assert_eq!(
            check("一加一等于几", "一加一等于二。", ""),
            Err(Rejection::LooksLikeReply)
        );
        assert_eq!(
            check(
                "What's the difference between TCP and UDP",
                "TCP is connection-oriented.",
                ""
            ),
            Err(Rejection::LooksLikeReply)
        );
        // 问句整理后还是问句；「什么来着」在前面的分句里不算问句
        ok(
            "你知道怎么优化这个 SQL 查询吗",
            "你知道怎么优化这个 SQL 查询吗？",
        );
        ok("一加一等于几", "一加一等于几？");
        ok(
            "把那个，什么来着，那个 Redis 的缓存清一下",
            "把 Redis 的缓存清一下。",
        );
        ok("到了没有快递", "快递到了没有？");
        // 照抄了提示词里的例句
        assert_eq!(
            check(
                "嗯嗯，好的，那我们就这么定了啊",
                "你那边好了没有？",
                "例子：「好了没有你那边」→「你那边好了没有？」"
            ),
            Err(Rejection::Rewritten)
        );
        // 短句里换了一大半字
        assert_eq!(
            check("好的，那我们就这么定了", "你那边好了没有？", ""),
            Err(Rejection::Rewritten)
        );
        // 删掉了大段内容
        assert_eq!(
            check(
                "这个价格是两百块一个月，比去年贵了不少，我们要重新考虑",
                "好。",
                ""
            ),
            Err(Rejection::LengthMismatch)
        );
    }
}
