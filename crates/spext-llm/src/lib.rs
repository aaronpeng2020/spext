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
//! - [`managed`]：按需启动、GPU 失败换 CPU、启动失败退避。校正和联想各用一个。
//! - [`completion`]：联想补全（M3）用的流式 `/completion` 客户端，能被别的线程取消、能提前收手。
//!
//! 联想补全的续写模型（基座模型）是另一个 llama-server 进程（[`server::ServerOptions::for_completion`]），
//! 和校正模型各管各的，理由和实测见 docs/m3.md。

pub mod catalog;
pub mod completion;
pub mod guard;
pub mod http;
pub mod managed;
pub mod server;
pub mod system;

pub use catalog::{recommend, Hardware, LlmModel, Recommendation, MODELS};
pub use guard::{is_guard_invocation, run_guard, GUARD_FLAG};
pub use server::{LlamaServer, ServerOptions, StartError};
