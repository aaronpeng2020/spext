//! 同步的设置（存在 Handy 设置文件的独立键 `spext_sync` 下）。**不含同步密钥**：密钥在系统的安全存储里（`secret.rs`）。

use serde::{Deserialize, Serialize};
use specta::Type;

pub const STORE_KEY: &str = "spext_sync";

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq, Type)]
#[serde(default)]
pub struct SyncSettings {
    /// 开着同步（用户「开始同步」或「加入」成功后为真，「停止同步」后为假）
    pub enabled: bool,
    /// 服务器地址（停止同步后留着，下次开始时预填）
    pub server: String,
    /// 邀请码（服务端要求时才有；只在新建同步空间时用）
    pub invite: Option<String>,
    /// 本机在设备列表里的名字
    pub device_name: String,
    /// 同步空间 id（从密钥派生，不是秘密）：钥匙串里的账户名，用同步码恢复密钥时核对
    pub space: String,
    /// 允许不加密的 http:// 连到非本机的服务器（局域网自建用，默认关）
    pub allow_insecure_http: bool,
    /// 加入时选了「先不上传本机已有的数据」，还没上传
    pub upload_pending: bool,
}
