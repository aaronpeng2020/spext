//! 评测脚本（eval/correction/run.py）用的命令行：和桌面端走同一套规则层、提示词组装、输出检查。
//!
//! 从标准输入读一行一个 JSON，标准输出一行一个 JSON：
//!
//! ```text
//! {"op":"prepare","text":"识别原文","rules":"可选，默认 DEFAULT_RULES",
//!  "lexicon_mode":"off|hints|rules（可选，默认 off）","fixture":{"lexicon":导出格式,"history":[句子…]}}
//!   → {"rule_text":"规则层结果","system":"…","user":"…<transcript>…</transcript>","hints":["会画→会话"],"replaced":["电闹→电脑"]}
//! {"op":"finish","rule_text":"…","system":"系统消息","output":"LLM 输出"}  （或 "result":"timeout" / "failed"）
//!   → {"text":"最终文本","status":"corrected|unchanged|fallback","reason":"timeout|…|null"}
//! ```
//!
//! 运行：`cargo run --example correction_cli --manifest-path crates/spext-core/Cargo.toml`

use serde_json::{json, Value};
use spext_core::correction::{self, LlmResult, Status};
use spext_core::lexicon;
use spext_core::prompt::{self, PromptContext};
use spext_core::rules::{self, RuleOptions};
use std::io::{BufRead, Write};

fn main() {
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout().lock();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        let req: Value = match serde_json::from_str(&line) {
            Ok(v) => v,
            Err(e) => {
                writeln!(stdout, "{}", json!({ "error": e.to_string() })).ok();
                continue;
            }
        };
        let s = |k: &str| req.get(k).and_then(Value::as_str).unwrap_or("").to_string();
        let reply = match s("op").as_str() {
            "prepare" => {
                let mut rule_text = rules::apply(&s("text"), &RuleOptions::default());
                let mut ctx = PromptContext::default();
                let mut replaced = Vec::new();
                let mode = s("lexicon_mode");
                if mode == "hints" || mode == "rules" {
                    let fx = req.get("fixture").cloned().unwrap_or(json!({}));
                    let lex = fx.get("lexicon").map(|v| v.to_string());
                    let history: Vec<String> = fx
                        .get("history")
                        .and_then(Value::as_array)
                        .map(|a| {
                            a.iter()
                                .filter_map(|t| t.as_str().map(String::from))
                                .collect()
                        })
                        .unwrap_or_default();
                    let idx = lexicon::index_from_fixture(lex.as_deref(), &history);
                    if mode == "rules" {
                        let (t, r) = idx.apply_replacements(&rule_text);
                        rule_text = t;
                        replaced = r
                            .into_iter()
                            .map(|r| format!("{}→{}", r.wrong, r.right))
                            .collect();
                    }
                    ctx.hints = idx.candidates(&rule_text, lexicon::index::MAX_HINTS);
                }
                let hints: Vec<String> = ctx
                    .hints
                    .iter()
                    .map(|h| format!("{}→{}", h.original, h.suggestion))
                    .collect();
                let r = prompt::build(&s("rules"), &rule_text, &ctx);
                json!({ "rule_text": rule_text, "system": r.system, "user": r.user, "hints": hints, "replaced": replaced })
            }
            "finish" => {
                let llm = match (
                    req.get("output").and_then(Value::as_str),
                    s("result").as_str(),
                ) {
                    (Some(out), _) => LlmResult::Output(out.to_string()),
                    (None, "timeout") => LlmResult::Timeout,
                    _ => LlmResult::Failed,
                };
                let out = correction::finish(&s("rule_text"), &s("system"), llm);
                let (status, reason) = match out.status {
                    Status::Corrected => ("corrected", None),
                    Status::Unchanged => ("unchanged", None),
                    Status::Fallback(r) => ("fallback", Some(r.code())),
                };
                json!({ "text": out.text, "status": status, "reason": reason })
            }
            other => json!({ "error": format!("unknown op {other:?}") }),
        };
        writeln!(stdout, "{reply}").ok();
        stdout.flush().ok();
    }
}
