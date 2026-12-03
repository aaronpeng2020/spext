//! 评测脚本（eval/correction/run.py）用的命令行：和桌面端走同一套规则层、提示词组装、输出检查。
//!
//! 从标准输入读一行一个 JSON，标准输出一行一个 JSON：
//!
//! ```text
//! {"op":"prepare","text":"识别原文","rules":"可选，默认 DEFAULT_RULES"}
//!   → {"rule_text":"规则层结果","system":"…","user":"<transcript>…</transcript>"}
//! {"op":"finish","rule_text":"…","system":"系统消息","output":"LLM 输出"}  （或 "result":"timeout" / "failed"）
//!   → {"text":"最终文本","status":"corrected|unchanged|fallback","reason":"timeout|…|null"}
//! ```
//!
//! 运行：`cargo run --example correction_cli --manifest-path crates/spext-core/Cargo.toml`

use serde_json::{json, Value};
use spext_core::correction::{self, LlmResult, Status};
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
                let rule_text = rules::apply(&s("text"), &RuleOptions::default());
                let r = prompt::build(&s("rules"), &rule_text, &PromptContext::default());
                json!({ "rule_text": rule_text, "system": r.system, "user": r.user })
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
