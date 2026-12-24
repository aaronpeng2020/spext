//! 自建识别翻译服务接进应用：把它设成默认识别方式后，识别、校正、翻译都由它做，
//! 不再用本地识别模型和 LLM。接口和纯逻辑在 `spext_core::gateway`。
//!
//! - 配置就是「线上识别」里类型是 `Gateway` 的服务商（`spext::asr`），[`active`] 说的是它启用了没有。
//! - **识别**：`asr::request` 直接调它的识别接口。逐字稿当识别结果（历史里的原文、撤销时换回的文本），
//!   一起返回的整理稿用 [`remember`] 记着。
//! - **校正**：「听写并校正」不再发请求，[`correct`] 拿这次识别的整理稿，过一遍校正的输出检查。
//! - **翻译**：语音翻译 [`voice`] 和文字翻译 [`translate`] 调它的翻译接口，译文过翻译的输出检查。
//!
//! 用户自己写的后处理提示词（改写成邮件之类）它做不了，仍走 LLM。

use crate::actions::ProcessedTranscription;
use log::{debug, warn};
use spext_core::asr::AsrError;
use spext_core::correction::{self as core_correction, LlmResult, Outcome, Status};
use spext_core::gateway as core;
use spext_core::text::content_len;
use spext_core::translate::{lang, Failure, Target};
use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::AppHandle;

use super::{asr, correction, translate as voice_translate};

/// 启用了的服务。
#[derive(Clone)]
pub(crate) struct Gateway {
    pub base_url: String,
    pub api_key: String,
    pub timeout_secs: u32,
}

/// 现在启用的自建服务；没启用时校正和翻译照旧走 LLM。
pub(crate) fn active(app: &AppHandle) -> Option<Gateway> {
    let settings = asr::load(app);
    let provider = settings.gateway()?;
    Some(Gateway {
        base_url: provider.base_url.clone(),
        api_key: settings.api_key(&provider.id),
        timeout_secs: provider.timeout_secs,
    })
}

// ---------------------------------------------------------------------------
// 校正
// ---------------------------------------------------------------------------

/// 最近几次识别的（逐字稿，整理稿）。校正紧跟着识别，留几条是因为听写和历史里的重试可能交错。
static POLISHED: Mutex<VecDeque<(String, String)>> = Mutex::new(VecDeque::new());
const KEEP: usize = 4;

/// 记下一次识别的整理稿，等 [`correct`] 按逐字稿来取。
pub(super) fn remember(text: &str, polished: String) {
    let mut kept = POLISHED.lock().unwrap_or_else(|e| e.into_inner());
    kept.retain(|(t, _)| t != text);
    if kept.len() == KEEP {
        kept.pop_front();
    }
    kept.push_back((text.to_string(), polished));
}

fn polished(text: &str) -> Option<String> {
    let kept = POLISHED.lock().unwrap_or_else(|e| e.into_inner());
    kept.iter().find(|(t, _)| t == text).map(|(_, p)| p.clone())
}

/// 「听写并校正」：用这次识别的整理稿。整理稿没过输出检查（删改太多）或服务没给时用逐字稿，
/// 逐字稿本身带标点、可以直接用，所以不算失败、不提示，只在历史里记下原因。
pub(super) fn correct(rules_text: &str, rule_text: &str) -> ProcessedTranscription {
    let outcome = match polished(rule_text) {
        Some(text) => core_correction::finish(rule_text, "", LlmResult::Output(text)),
        None => Outcome {
            text: rule_text.to_string(),
            status: Status::Unchanged,
        },
    };
    debug!(
        "Correction from the recognition service: {:?}",
        outcome.status
    );
    let mut processed = correction::processed(rules_text, outcome, None);
    processed.post_process_failed = false;
    processed
}

// ---------------------------------------------------------------------------
// 翻译
// ---------------------------------------------------------------------------

async fn request(gateway: &Gateway, text: &str, language_id: u32) -> Result<String, AsrError> {
    let response = asr::client()?
        .post(core::translate_url(&gateway.base_url))
        .timeout(Duration::from_secs(gateway.timeout_secs.into()))
        .header(reqwest::header::CONTENT_TYPE, "application/json")
        .bearer_auth(gateway.api_key.trim())
        .body(core::translate_body(text, language_id))
        .send()
        .await
        .map_err(asr::classify)?;
    let status = response.status().as_u16();
    let body = response.text().await.map_err(asr::classify)?;
    core::parse_translation(status, &body)
}

/// 翻译一段文字。`terms` 是词库里的英文术语，译文里留下来的照它的写法。
pub(super) async fn translate(
    gateway: &Gateway,
    text: &str,
    target: &Target,
    terms: &[String],
) -> Result<String, Failure> {
    let language_id = core::language_id(target).ok_or(Failure::UnsupportedLanguage)?;
    let started = Instant::now();
    let text = text.trim();
    let mut out = String::with_capacity(text.len());
    for (paragraph, gap) in core::paragraphs(text) {
        if content_len(paragraph) == 0 {
            // 分隔线之类，没有可译的字
            out.push_str(paragraph);
        } else {
            let translated = request(gateway, paragraph, language_id)
                .await
                .map_err(|e| {
                    warn!("Translation request failed: {e}");
                    core::failure(&e)
                })?;
            out.push_str(&translated);
        }
        out.push_str(gap);
    }
    let result = core::finish_translation(text, target, terms, &out);
    debug!(
        "Translation to {} in {:?}: {}",
        target.name,
        started.elapsed(),
        result.as_ref().map_or_else(|f| f.code(), |_| "ok")
    );
    result
}

/// 语音翻译：先取整理稿（去掉了口头禅和改口），再把它译成目标语言。
/// 说的已经是目标语言时只整理；没译成时粘贴整理后的原文，并提示「翻译失败，已输入原文」。
pub(super) async fn voice(
    gateway: &Gateway,
    rules_text: &str,
    rule_text: &str,
    target: &Target,
    terms: &[String],
) -> ProcessedTranscription {
    let mut corrected = correct(rules_text, rule_text);
    let source = corrected.final_text.clone();
    let detected = lang::detect(&source);
    let record = |status: &str, failure: Option<Failure>, latency: Option<Duration>| {
        voice_translate::record(target, detected, status, failure, latency)
    };
    if lang::already_in(detected, target) {
        if let Some(c) = corrected.spext_correction.as_mut() {
            c.translation = Some(record(voice_translate::SAME_LANGUAGE, None, None));
        }
        return corrected;
    }
    let started = Instant::now();
    let result = translate(gateway, &source, target, terms).await;
    let elapsed = Some(started.elapsed());
    match result {
        Ok(text) => voice_translate::translated(
            text,
            None,
            record(voice_translate::TRANSLATED, None, elapsed),
        ),
        Err(failure) => {
            let mut rec = record(voice_translate::FALLBACK, Some(failure), elapsed);
            rec.corrected = source != rule_text;
            corrected.post_process_failed = true;
            if let Some(c) = corrected.spext_correction.as_mut() {
                c.translation = Some(rec);
            }
            corrected
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::mpsc;

    /// 本地的模拟服务：依次按 `replies` 回复，每个连接一次。返回服务和收到的请求。
    fn serve(replies: Vec<(u16, String)>) -> (Gateway, mpsc::Receiver<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            for (status, body) in replies {
                let Ok((mut stream, _)) = listener.accept() else {
                    return;
                };
                stream
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                let mut request = Vec::new();
                let mut buf = [0u8; 65536];
                loop {
                    let n = stream.read(&mut buf).unwrap_or(0);
                    request.extend_from_slice(&buf[..n]);
                    let text = String::from_utf8_lossy(&request);
                    let done = text.split_once("\r\n\r\n").is_some_and(|(head, body)| {
                        let len = head
                            .to_lowercase()
                            .lines()
                            .find_map(|l| l.strip_prefix("content-length:")?.trim().parse().ok())
                            .unwrap_or(0);
                        body.len() >= len
                    });
                    if n == 0 || done {
                        break;
                    }
                }
                let _ = tx.send(String::from_utf8_lossy(&request).into_owned());
                let _ = stream.write_all(
                    format!(
                        "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    )
                    .as_bytes(),
                );
            }
        });
        let gateway = Gateway {
            base_url: format!("http://{addr}"),
            api_key: "key-1".into(),
            timeout_secs: 5,
        };
        (gateway, rx)
    }

    fn reply(translation: &str) -> (u16, String) {
        (
            200,
            serde_json::json!({ "translation": translation }).to_string(),
        )
    }

    fn target(code: &str) -> Target {
        Target::parse(code).unwrap()
    }

    /// 请求体里的原文。
    fn sent(request: &str) -> String {
        let (_, body) = request.split_once("\r\n\r\n").unwrap();
        let json: serde_json::Value = serde_json::from_str(body).unwrap();
        json["text"].as_str().unwrap().to_string()
    }

    #[test]
    fn correction_uses_the_polished_text_of_the_same_recognition() {
        let raw = "嗯我们明天，不对，后天下午三点开会。";
        remember(raw, "我们后天下午三点开会。".into());
        let p = correct("rules", raw);
        assert_eq!(p.final_text, "我们后天下午三点开会。");
        assert_eq!(
            p.post_processed_text.as_deref(),
            Some("我们后天下午三点开会。")
        );
        assert_eq!(p.spext_correction.unwrap().status, "corrected");
        // 别的文字没有整理稿：原样用
        let p = correct("rules", "别的一句话。");
        assert_eq!(p.final_text, "别的一句话。");
        assert!(!p.post_process_failed);
        assert_eq!(p.spext_correction.unwrap().status, "unchanged");
    }

    #[test]
    fn a_polished_text_that_lost_the_content_is_not_used_and_not_reported() {
        let raw = "这个接口的返回值需要加注释，测试环境的证书也快要过期了，记得换。";
        remember(raw, "好。".into());
        let p = correct("rules", raw);
        assert_eq!(p.final_text, raw);
        assert_eq!(p.post_processed_text, None);
        assert!(!p.post_process_failed);
        let record = p.spext_correction.unwrap();
        assert_eq!(record.status, "fallback");
        assert_eq!(record.reason.as_deref(), Some("length_mismatch"));
    }

    #[test]
    fn only_the_last_few_polished_texts_are_kept() {
        for i in 0..10 {
            remember(&format!("第 {i} 句逐字稿"), format!("第 {i} 句"));
        }
        assert_eq!(polished("第 0 句逐字稿"), None);
        assert_eq!(polished("第 9 句逐字稿").as_deref(), Some("第 9 句"));
        assert!(POLISHED.lock().unwrap().len() <= KEEP);
    }

    #[tokio::test]
    async fn a_translation_request_has_the_key_and_the_language_id() {
        let (gateway, rx) = serve(vec![reply("Let's meet tomorrow.")]);
        let out = translate(&gateway, " 我们明天见 ", &target("en"), &[]).await;
        assert_eq!(out, Ok("Let's meet tomorrow.".into()));
        let request = rx.recv().unwrap();
        assert!(
            request.starts_with("POST /v1/translate HTTP/1.1"),
            "{request}"
        );
        assert!(request.contains("authorization: Bearer key-1"), "{request}");
        assert!(request.contains("\"target\":2"), "{request}");
        assert_eq!(sent(&request), "我们明天见");
    }

    #[tokio::test]
    async fn blank_lines_between_paragraphs_are_kept() {
        let (gateway, rx) = serve(vec![reply("First."), reply("Second,\nand more.")]);
        let text = "第一段。\n\n---\n\n第二段，\n还有一行。";
        let out = translate(&gateway, text, &target("en"), &[]).await;
        assert_eq!(out, Ok("First.\n\n---\n\nSecond,\nand more.".into()));
        // 分隔线不发给服务
        assert_eq!(sent(&rx.recv().unwrap()), "第一段。");
        assert_eq!(sent(&rx.recv().unwrap()), "第二段，\n还有一行。");
        assert!(rx.recv().is_err());
    }

    #[tokio::test]
    async fn translation_failures_have_a_reason() {
        let (gateway, _rx) = serve(vec![(500, "{}".into())]);
        assert_eq!(
            translate(&gateway, "你好", &target("en"), &[]).await,
            Err(Failure::RequestFailed)
        );
        let (gateway, _rx) = serve(vec![reply("我们明天下午开会")]);
        assert_eq!(
            translate(&gateway, "我们明天下午开会", &target("en"), &[]).await,
            Err(Failure::EchoedSource)
        );
        // 服务不支持的语言：不发请求
        let (gateway, rx) = serve(vec![]);
        assert_eq!(
            translate(&gateway, "你好", &target("文言文"), &[]).await,
            Err(Failure::UnsupportedLanguage)
        );
        assert!(rx.recv().is_err());
    }

    #[tokio::test]
    async fn voice_translation_starts_from_the_polished_text() {
        let raw = "嗯我周三过去，不对，周四过去。";
        remember(raw, "我周四过去。".into());
        let (gateway, rx) = serve(vec![reply("I'll go over on Thursday.")]);
        let p = voice(&gateway, "rules", raw, &target("en"), &[]).await;
        assert_eq!(sent(&rx.recv().unwrap()), "我周四过去。");
        assert_eq!(p.final_text, "I'll go over on Thursday.");
        assert!(!p.post_process_failed);
        let t = p.spext_correction.unwrap().translation.unwrap();
        assert_eq!(t.status, voice_translate::TRANSLATED);
        assert_eq!(t.source_lang.as_deref(), Some("zh-Hans"));
        assert!(t.latency_ms.is_some());
    }

    #[tokio::test]
    async fn a_failed_voice_translation_pastes_the_polished_original() {
        let raw = "嗯这个接口要重新设计，对。";
        remember(raw, "这个接口要重新设计。".into());
        let (gateway, _rx) = serve(vec![(502, String::new())]);
        let p = voice(&gateway, "rules", raw, &target("en"), &[]).await;
        assert_eq!(p.final_text, "这个接口要重新设计。");
        assert!(p.post_process_failed);
        let t = p.spext_correction.unwrap().translation.unwrap();
        assert_eq!(t.status, voice_translate::FALLBACK);
        assert_eq!(t.reason.as_deref(), Some("request_failed"));
        assert!(t.corrected);
    }

    #[tokio::test]
    async fn text_already_in_the_target_language_is_only_polished() {
        let raw = "嗯今天天气不错啊。";
        remember(raw, "今天天气不错。".into());
        let (gateway, rx) = serve(vec![]);
        let p = voice(&gateway, "rules", raw, &target("zh-Hans"), &[]).await;
        assert_eq!(p.final_text, "今天天气不错。");
        assert!(!p.post_process_failed);
        assert_eq!(
            p.spext_correction.unwrap().translation.unwrap().status,
            voice_translate::SAME_LANGUAGE
        );
        assert!(rx.recv().is_err());
    }

    /// 端到端：把翻译评测的用例发给一个真实的服务，走应用自己的翻译路径（[`translate`]）。默认不跑：
    ///
    /// ```sh
    /// SPEXT_GATEWAY_E2E_URL=http://127.0.0.1:8080 SPEXT_GATEWAY_E2E_KEY=... \
    ///   cargo test --lib e2e_gateway_translate -- --ignored --nocapture
    /// ```
    ///
    /// 可选：`SPEXT_GATEWAY_E2E_GAP_MS`（两条之间至少隔多久，服务限流时用）。
    /// 输出 TSV：id、用时（毫秒）、结果（`ok` 或失败原因）、译文、原文。
    #[tokio::test]
    #[ignore]
    async fn e2e_gateway_translate() {
        let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
        let gateway = Gateway {
            base_url: env("SPEXT_GATEWAY_E2E_URL").expect("set SPEXT_GATEWAY_E2E_URL"),
            api_key: env("SPEXT_GATEWAY_E2E_KEY").unwrap_or_default(),
            timeout_secs: 30,
        };
        let gap = env("SPEXT_GATEWAY_E2E_GAP_MS").and_then(|v| v.parse().ok());
        let cases = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../eval/translation/cases.jsonl"
        );
        for line in std::fs::read_to_string(cases).unwrap().lines() {
            let case: serde_json::Value = serde_json::from_str(line).unwrap();
            let input = case["input"].as_str().unwrap();
            let terms: Vec<String> = case["terms"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|t| t.as_str())
                .filter(|t| input.to_lowercase().contains(&t.to_lowercase()))
                .map(String::from)
                .collect();
            let started = Instant::now();
            let result = translate(
                &gateway,
                input,
                &target(case["target"].as_str().unwrap()),
                &terms,
            )
            .await;
            let elapsed = started.elapsed();
            println!(
                "{}\t{}\t{}\t{:?}\t{:?}",
                case["id"].as_str().unwrap(),
                elapsed.as_millis(),
                result.as_ref().map_or_else(|f| f.code(), |_| "ok"),
                result.unwrap_or_default(),
                input
            );
            let gap = Duration::from_millis(gap.unwrap_or(0));
            tokio::time::sleep(gap.saturating_sub(elapsed)).await;
        }
    }
}
