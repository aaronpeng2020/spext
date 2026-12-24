//! SPEXT 的共享核心库。
//!
//! 校正、线上识别、词库、同步的逻辑都放在这里，桌面端（`src-tauri`）以路径依赖引用，以后 iOS 通过
//! UniFFI 调用（见 docs/PLAN.md 5.1、5.3 节）。这个库不依赖 Tauri、不做网络请求：
//! LLM 请求、线上识别请求由调用方用自己的客户端发出，结果再交回 [`correction::finish`]、
//! [`asr::parse_response`]。唯一读写的文件是个人词库的 SQLite（[`lexicon::Store`]，路径由调用方给）。
//!
//! 一次「听写并校正」的流水线：
//!
//! 1. 识别结果先经 Handy 已有的整理（简繁转换 → 自定义词 → 英文口头禅 → 口吃和空白），
//!    再经 [`rules::apply`]（中文口头禅 → 标点规范化 → 中英文间距 → 首尾清理）。这一步的结果叫「规则层结果」。
//!    规则层之后是个人词库的直接替换（[`lexicon::LexiconIndex::apply_replacements`]，只用满足保守条件的改正对）。
//! 2. [`prompt::build`] 把校正规则和规则层结果组装成一次对话请求；个人词库找到的同音候选
//!    （[`lexicon::LexiconIndex::candidates`]）作为提示一起放进去。
//! 3. 调用方在时间预算内拿到 LLM 的输出（或超时、失败）。
//! 4. [`correction::finish`] 用 [`check::check`] 检查输出，能用就用，不能用就退回规则层结果并给出原因。
//! 5. 粘贴后可以用 [`undo::plan`] 算出怎样把刚粘贴的校正结果换回规则层结果。

pub mod asr;
pub mod autocomplete;
pub mod check;
pub mod correction;
pub mod gateway;
pub mod lexicon;
pub mod prompt;
pub mod rules;
pub mod text;
pub mod translate;
pub mod undo;
