//! SPEXT 的本机 LLM（M1 工作包 7）。
//!
//! 推理用 llama.cpp 自带的 `llama-server`，作为独立进程随应用分发、按需启动（选型理由见
//! docs/m1.md「工作包 7」）。这个 crate 不依赖 Tauri，管这几件事：
//!
//! - [`server`]：选端口、生成本次的 API 密钥、拼参数、启动、等模型加载完、判断进程还在不在、结束。
//! - [`guard`]：守护进程。应用退出、崩溃、被强制结束时 llama-server 跟着退出，不留孤儿进程。
//! - [`catalog`]：可下载的校正模型（固定版本、大小、sha256、许可证）和按硬件推荐。
//! - [`system`]：本机物理内存。
//! - [`http`]：极简的本机 HTTP/1.1 客户端，只用来查 `/health` 和测试，正式请求走应用自己的客户端。
//!
//! 以后的联想补全（M3）也用同一个 [`server::LlamaServer`]：llama-server 的 `/completion`
//! 带 `cache_prompt`、上下文检查点，可以直接做前缀缓存。

pub mod catalog;
pub mod guard;
pub mod http;
pub mod server;
pub mod system;

pub use catalog::{recommend, Hardware, LlmModel, Recommendation, MODELS};
pub use guard::{is_guard_invocation, run_guard, GUARD_FLAG};
pub use server::{LlamaServer, ServerOptions, StartError};
