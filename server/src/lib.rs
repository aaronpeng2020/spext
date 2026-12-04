//! SPEXT 同步协议的参考服务端（docs/sync-protocol.md）：只存密文、记录 id、版本、设备 id、删除标记和序号，
//! 看不到内容。SQLite 存储，hyper 提供 HTTP。部署见 server/README.md。

pub mod http;
pub mod limiter;
pub mod policy;
pub mod service;
pub mod store;
