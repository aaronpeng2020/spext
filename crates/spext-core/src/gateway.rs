//! 自建识别翻译服务：一个地址、一把密钥，识别、整理和翻译都由它做。
//!
//! 和只管转写的 OpenAI 兼容接口（[`crate::asr`]）不同，这种服务一次识别同时给出逐字稿和整理稿，
//! 另有翻译接口。所以把它设成默认识别方式后，就不再需要本地识别模型和 LLM。
//! 接口（`{base}` 形如 `https://example.com/v1`，鉴权都是 `Authorization: Bearer <密钥>`）：
//!
//! | 请求 | 请求体 | 返回 |
//! |---|---|---|
//! | `GET {base}/models` | 无 | 不看内容，只用来叫醒服务、预热连接 |
//! | `POST {base}/transcribe` | 整段音频（`audio/flac` 或 `audio/wav`） | `{"result_text": 逐字稿, "result_text_v2": 整理稿}` |
//! | `POST {base}/translate` | `{"text", "source", "target", "translate_type"}` | `{"translation": 译文}` |
//!
//! 这里只有纯逻辑，请求由调用方用自己的 HTTP 客户端发（桌面端见 `src-tauri/src/spext/gateway.rs`）。

use crate::asr::{self, AsrError, Transcript};
use crate::translate::{self, check, Failure, Target};
use std::time::Duration;

/// 用户填的地址 → 接口的前缀。只填了域名时补上 `/v1`。
pub fn base(base_url: &str) -> String {
    let url = base_url.trim().trim_end_matches('/');
    let has_path = url
        .split_once("://")
        .is_some_and(|(_, rest)| rest.contains('/'));
    if has_path {
        url.to_string()
    } else {
        format!("{url}/v1")
    }
}

pub fn models_url(base_url: &str) -> String {
    format!("{}/models", base(base_url))
}

pub fn transcribe_url(base_url: &str) -> String {
    format!("{}/transcribe", base(base_url))
}

pub fn translate_url(base_url: &str) -> String {
    format!("{}/translate", base(base_url))
}

/// 识别请求的超时：设定值 + 录音时长的两倍，最多 5 分钟（这类服务处理一段录音的时间大致和录音等长）。
pub fn timeout(configured_secs: u32, audio_secs: f32) -> Duration {
    let extra = audio_secs.max(0.0) as f64 * 2.0;
    Duration::from_secs_f64((configured_secs as f64 + extra).min(300.0))
}

/// 识别接口的返回：逐字稿当识别文本，整理稿另放。没有逐字稿的用 `text`；两个字段都没有算格式不对。
pub fn parse_transcript(status: u16, body: &str) -> Result<Transcript, AsrError> {
    let json = asr::json_body(status, body)?;
    let field = |name: &str| {
        json.get(name)
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
    };
    let filled = |name: &str| field(name).filter(|s| !s.is_empty());
    let text = filled("result_text")
        .or_else(|| field("text"))
        .or_else(|| field("result_text"))
        .ok_or_else(|| AsrError::BadResponse("no \"result_text\" or \"text\" field".to_string()))?;
    Ok(Transcript {
        text,
        polished: filled("result_text_v2"),
    })
}

/// 服务的语言编号和它们的名字：内置语言用代码，其余是用户自己填的语言名（去掉末尾的「文」「语」）。
const LANGUAGES: &[(u32, &[&str])] = &[
    (1, &["zh-hans"]),
    (2, &["en"]),
    (3, &["ko"]),
    (4, &["ja"]),
    (5, &["zh-hant"]),
    (6, &["vi", "越南", "vietnamese"]),
    (7, &["ar", "阿拉伯", "arabic"]),
    (8, &["th", "泰", "泰国", "thai"]),
    (9, &["es"]),
    (10, &["de"]),
    (11, &["ms", "马来", "马来西亚", "malay"]),
    (12, &["it", "意大利", "italian"]),
    (13, &["pt"]),
    (14, &["id", "印尼", "印度尼西亚", "indonesian"]),
    (15, &["ru"]),
    (16, &["tr", "土耳其", "turkish"]),
    (17, &["fr"]),
];

/// 译成这种语言时用的编号；服务不支持的返回 `None`。
pub fn language_id(target: &Target) -> Option<u32> {
    let name = target.code().unwrap_or(target.name.trim()).to_lowercase();
    let name = name.trim_end_matches(['文', '语', '語']);
    LANGUAGES
        .iter()
        .find(|(_, names)| names.contains(&name))
        .map(|(id, _)| *id)
}

/// 翻译接口的请求体（原文语言由服务判断）。
pub fn translate_body(text: &str, language_id: u32) -> String {
    serde_json::json!({
        "text": text,
        "source": 0,
        "target": language_id,
        "translate_type": 1,
    })
    .to_string()
}

/// 翻译接口的返回 → 译文。
pub fn parse_translation(status: u16, body: &str) -> Result<String, AsrError> {
    let json = asr::json_body(status, body)?;
    match json.get("translation").and_then(|v| v.as_str()) {
        Some(text) => Ok(text.trim().to_string()),
        None => Err(AsrError::BadResponse("no \"translation\" field".into())),
    }
}

/// 请求失败 → 翻译没成的原因。
pub fn failure(error: &AsrError) -> Failure {
    match error {
        AsrError::Timeout => Failure::Timeout,
        AsrError::NotConfigured => Failure::NotConfigured,
        _ => Failure::RequestFailed,
    }
}

/// 检查整段译文，统一写法。它是翻译服务，不会像 LLM 那样答话，所以只查
/// [`check::check_translation`] 那几条；也收不了术语表，译文里少了要保留的术语不算失败，
/// 留下来的照词库的写法。
pub fn finish_translation(
    source: &str,
    target: &Target,
    lexicon_terms: &[String],
    output: &str,
) -> Result<String, Failure> {
    let output = output.trim();
    let lower = output.to_lowercase();
    let mut terms = check::protected_terms(source, lexicon_terms);
    terms.retain(|t| lower.contains(&t.to_lowercase()));
    check::check_translation(source, output, target, &terms)?;
    Ok(translate::normalize(output, target, &terms))
}

/// 按空行切成几段，返回（段落，它后面的空行）。服务会把连续的空行并成一个换行，
/// 所以逐段翻译、再把原来的空行放回去。拼起来等于原文。
pub fn paragraphs(text: &str) -> Vec<(&str, &str)> {
    let mut out = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        // 段落到第一处「换行 + 只有空白的行」为止
        let mut at = None;
        for (i, _) in rest.match_indices('\n') {
            let blank = rest[i..].len() - rest[i..].trim_start().len();
            if rest[i..i + blank].matches('\n').count() >= 2 {
                at = Some((i, i + blank));
                break;
            }
        }
        match at {
            Some((start, end)) => {
                out.push((&rest[..start], &rest[start..end]));
                rest = &rest[end..];
            }
            None => {
                out.push((rest, ""));
                break;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls_accept_a_bare_host_or_a_prefix() {
        for url in [
            "https://asr.example.com",
            " https://asr.example.com/ ",
            "https://asr.example.com/v1",
            "https://asr.example.com/v1/",
        ] {
            assert_eq!(
                transcribe_url(url),
                "https://asr.example.com/v1/transcribe",
                "{url}"
            );
        }
        assert_eq!(
            translate_url("http://127.0.0.1:8790/api"),
            "http://127.0.0.1:8790/api/translate"
        );
        assert_eq!(
            models_url("http://127.0.0.1:8790"),
            "http://127.0.0.1:8790/v1/models"
        );
    }

    #[test]
    fn the_timeout_allows_twice_the_recording() {
        assert_eq!(timeout(30, 0.0), Duration::from_secs(30));
        assert_eq!(timeout(30, 60.0), Duration::from_secs(150));
        assert_eq!(timeout(30, 10_000.0), Duration::from_secs(300));
    }

    #[test]
    fn transcripts_keep_both_versions() {
        let body = r#"{"text":"我们后天开会。","result_text":" 我们明天，不对，后天开会。 ","result_text_v2":"我们后天开会。","translate_text":""}"#;
        assert_eq!(
            parse_transcript(200, body),
            Ok(Transcript {
                text: "我们明天，不对，后天开会。".into(),
                polished: Some("我们后天开会。".into()),
            })
        );
        // 没有整理稿
        assert_eq!(
            parse_transcript(200, r#"{"text":"你好","result_text":"你好。"}"#),
            Ok(Transcript {
                text: "你好。".into(),
                polished: None,
            })
        );
        // 只有 text；没听到说话时是空串
        for (body, text) in [
            (r#"{"text":"你好"}"#, "你好"),
            (r#"{"text":"","result_text":"","result_text_v2":null}"#, ""),
            (r#"{"result_text":""}"#, ""),
        ] {
            assert_eq!(
                parse_transcript(200, body),
                Ok(Transcript {
                    text: text.into(),
                    polished: None,
                }),
                "{body}"
            );
        }
    }

    #[test]
    fn errors_are_classified_like_other_services() {
        let reason = |r: Result<Transcript, AsrError>| r.unwrap_err().reason();
        assert_eq!(
            reason(parse_transcript(401, r#"{"error":"unauthorized"}"#)),
            "auth"
        );
        assert_eq!(reason(parse_transcript(500, "{}")), "server");
        assert_eq!(reason(parse_transcript(200, "<html>")), "bad_response");
        assert_eq!(reason(parse_transcript(200, "{}")), "bad_response");
        assert_eq!(
            parse_translation(429, "").unwrap_err().reason(),
            "rate_limited"
        );
        assert_eq!(
            parse_translation(200, r#"{"text":"你好"}"#)
                .unwrap_err()
                .reason(),
            "bad_response"
        );
    }

    #[test]
    fn every_built_in_language_and_some_names_have_an_id() {
        for l in crate::translate::lang::LANGUAGES {
            assert!(
                language_id(&Target::parse(l.code).unwrap()).is_some(),
                "{}",
                l.code
            );
        }
        let id = |name: &str| language_id(&Target::parse(name).unwrap());
        assert_eq!(id("英文"), Some(2));
        assert_eq!(id("zh-Hant"), Some(5));
        assert_eq!(id("越南语"), Some(6));
        assert_eq!(id("泰文"), Some(8));
        assert_eq!(id("Malay"), Some(11));
        assert_eq!(id("印尼语"), Some(14));
        assert_eq!(id("文言文"), None);
        assert_eq!(id("荷兰语"), None);
    }

    #[test]
    fn a_translation_round_trip() {
        let body: serde_json::Value =
            serde_json::from_str(&translate_body("第一行\n\"第二行\"", 2)).unwrap();
        assert_eq!(
            body,
            serde_json::json!({"text": "第一行\n\"第二行\"", "source": 0, "target": 2, "translate_type": 1})
        );
        let reply = r#"{"text":"你好","translation":" Hello ","source":0,"target":2}"#;
        assert_eq!(parse_translation(200, reply), Ok("Hello".into()));
        for (error, expected) in [
            (AsrError::Timeout, Failure::Timeout),
            (AsrError::NotConfigured, Failure::NotConfigured),
            (
                parse_translation(500, "").unwrap_err(),
                Failure::RequestFailed,
            ),
        ] {
            assert_eq!(failure(&error), expected);
        }
    }

    #[test]
    fn missing_terms_are_fine_but_wrong_output_is_not() {
        let finish = |source: &str, target: &str, terms: &[&str], output: &str| {
            let terms: Vec<String> = terms.iter().map(|t| t.to_string()).collect();
            finish_translation(source, &Target::parse(target).unwrap(), &terms, output)
        };
        // 术语被译掉了：照用
        assert_eq!(
            finish("Open it in Cursor", "zh-Hans", &["Cursor"], "用光标打开"),
            Ok("用光标打开".into())
        );
        // 术语还在：照词库的写法，也不拉低中文的比例
        assert_eq!(
            finish(
                "Kafka consumer keeps rebalancing on CI",
                "zh-Hans",
                &["Kafka"],
                "kafka consumer在CI上一直rebalance."
            ),
            Ok("Kafka consumer 在 CI 上一直 rebalance。".into())
        );
        // 原文没有问号，译文也没有：LLM 的译文会当成答话，这里照用
        assert_eq!(
            finish(
                "就是说这个功能下周能上线吗",
                "en",
                &[],
                "So can this feature go live next week"
            ),
            Ok("So can this feature go live next week".into())
        );
        // 没翻
        assert_eq!(
            finish("我们明天下午三点开会", "en", &[], "我们明天下午三点开会"),
            Err(Failure::EchoedSource)
        );
        assert_eq!(finish("你好", "en", &[], ""), Err(Failure::Empty));
        // 换行保留
        assert_eq!(
            finish(
                "First line\n\nSecond line",
                "zh-Hans",
                &[],
                "第一行\n\n第二行"
            ),
            Ok("第一行\n\n第二行".into())
        );
    }

    #[test]
    fn paragraphs_put_back_together_are_the_original() {
        for text in [
            "一段",
            "一段\n两行",
            "第一段\n\n第二段",
            "第一段\n  \n\n第二段\n还是第二段\n\n第三段",
            "\n\n开头有空行",
            "结尾有空行\n\n",
            "",
        ] {
            let joined: String = paragraphs(text)
                .iter()
                .flat_map(|(p, gap)| [*p, *gap])
                .collect();
            assert_eq!(joined, text);
        }
        assert_eq!(
            paragraphs("甲\n乙\n\n丙"),
            vec![("甲\n乙", "\n\n"), ("丙", "")]
        );
    }
}
