//! SPEXT 的 iOS 绑定（M6 工作包 1，设计见 docs/m6.md）。
//!
//! 用 UniFFI 把 `spext-core`、`spext-sync` 导出成 Swift。这里只做类型转换和对象的生命周期，
//! 逻辑都在那两个 crate 里，和桌面端是同一份。
//!
//! - [`correction`]：规则层、校正提示词、输出检查和退回判定、撤销。纯函数，任何线程都能调。
//! - [`translate`]：语音翻译和文字翻译的提示词、语言判断、输出检查、长文分段。纯函数。
//! - [`autocomplete`]：联想的取窗口、提示词、清理、按词切分、个人化检索（[`autocomplete::Retriever`] 对象）。
//! - [`lexicon`]：个人词库（`spext.db`），[`lexicon::Lexicon`] 对象。
//! - [`history`]：历史（`history.db`，和桌面端同样的表），[`history::HistoryStore`] 对象。
//! - [`asr`]：线上识别的请求体、超时、返回解析（HTTP 由 Swift 发）。纯函数。
//! - [`sync`]：同步引擎，[`sync::SyncClient`] 对象；HTTP 由 Swift 实现 [`sync::HttpTransport`]。
//!
//! 线程：所有对象都是 `Send + Sync`（内部加锁），可以从任意线程调；碰数据库和网络的方法会阻塞，
//! 不要在主线程调。数据库连接懒打开，`close()` 释放（iOS 挂起前调，见 docs/m6.md「两个进程」）。

pub mod asr;
pub mod autocomplete;
pub mod correction;
pub mod history;
pub mod lexicon;
pub mod sync;
pub mod translate;

uniffi::setup_scaffolding!();

/// 这个库的版本（Swift 侧核对用的是不是同一次构建）。
#[uniffi::export]
pub fn spext_core_version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

/// jieba 词典载入了没有（键盘里看内存用）。
#[uniffi::export]
pub fn dictionary_loaded() -> bool {
    spext_core::lexicon::dict::is_loaded()
}

/// 现在就载入 jieba 词典（约 14 万词，解析成哈希表和前缀树）。一个进程只载一次，之后常驻。
/// 主应用可以在启动后放到后台线程里调，第一句话就不用等；键盘不调，等第一次要用时再载。
#[uniffi::export]
pub fn preload_dictionary() {
    let _ = spext_core::lexicon::dict::get();
}

/// 现在的毫秒时间戳（和库里各处 `*_at` 同一个口径）。
#[uniffi::export]
pub fn now_ms() -> i64 {
    spext_core::lexicon::now_ms()
}
