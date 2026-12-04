//! SPEXT 的多端同步（M5）：同步密钥和派生、端到端加密、协议、HTTP 客户端、本地库的变更采集和合并、同步引擎。
//! 不依赖 Tauri；iOS 以后通过 UniFFI 用同一份。协议见 docs/sync-protocol.md，设计见 docs/m5.md。

pub mod backoff;
pub mod conformance;
pub mod crypto;
pub mod docs;
pub mod engine;
pub mod hlc;
pub mod hooks;
pub mod key;
pub mod local;
pub mod protocol;
pub mod transport;

pub use engine::{
    Account, DeviceView, Engine, JoinOptions, JoinPreview, Options, Paths, Progress, Rotation,
    Status, SyncError, SyncReport,
};
pub use key::{Pairing, SyncKey};
