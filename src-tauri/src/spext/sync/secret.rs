//! 同步密钥的存取（M5 工作包 2）。密钥能读写同步空间里的全部数据，不放设置文件，放系统的安全存储：
//! macOS 的钥匙串、Windows 的凭据管理器（`keyring` crate）。测试用 [`MemoryStore`]，不碰真实的钥匙串。
//!
//! 【推断】macOS 上钥匙串条目认「创建它的程序的签名」。应用现在是临时签名（每次构建都变），所以更新应用后第一次读
//! 系统会弹框问是否允许；用户点了「拒绝」或读失败时 [`SecretStore::get`] 返回错误，应用不清配置，
//! 让用户「重试」或「用同步码恢复」（见 docs/m5.md 工作包 2「密钥怎么存」）。

use std::collections::HashMap;
use std::sync::Mutex;

/// 钥匙串里的服务名（账户名是同步空间 id）。
pub const SERVICE: &str = "ai.spext.app.sync";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SecretError {
    /// 这个系统没有接安全存储（只接了 macOS 和 Windows）
    Unsupported,
    /// 读写失败（用户拒绝了授权、钥匙串锁着、系统出错）。里面是给日志的说明
    Failed(String),
}

impl std::fmt::Display for SecretError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SecretError::Unsupported => write!(f, "no secure storage on this system"),
            SecretError::Failed(e) => write!(f, "secure storage error: {e}"),
        }
    }
}

/// 同步密钥存哪。`account` 是同步空间 id。
pub trait SecretStore: Send + Sync {
    /// 没有存过返回 `Ok(None)`；读不到（拒绝授权等）返回错误。
    fn get(&self, account: &str) -> Result<Option<String>, SecretError>;
    fn set(&self, account: &str, secret: &str) -> Result<(), SecretError>;
    /// 没有存过也算成功。
    fn delete(&self, account: &str) -> Result<(), SecretError>;
}

/// 放在内存里（测试用）。`fail_reads` 置真时模拟「读不到钥匙串」。
#[derive(Default)]
pub struct MemoryStore {
    items: Mutex<HashMap<String, String>>,
    pub fail_reads: std::sync::atomic::AtomicBool,
}

impl MemoryStore {
    fn items(&self) -> std::sync::MutexGuard<'_, HashMap<String, String>> {
        self.items.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn len(&self) -> usize {
        self.items().len()
    }

    pub fn is_empty(&self) -> bool {
        self.items().is_empty()
    }
}

impl SecretStore for MemoryStore {
    fn get(&self, account: &str) -> Result<Option<String>, SecretError> {
        if self.fail_reads.load(std::sync::atomic::Ordering::SeqCst) {
            return Err(SecretError::Failed("denied (test)".into()));
        }
        Ok(self.items().get(account).cloned())
    }

    fn set(&self, account: &str, secret: &str) -> Result<(), SecretError> {
        self.items().insert(account.into(), secret.into());
        Ok(())
    }

    fn delete(&self, account: &str) -> Result<(), SecretError> {
        self.items().remove(account);
        Ok(())
    }
}

/// 系统的安全存储（macOS 钥匙串、Windows 凭据管理器）。别的系统上都返回 [`SecretError::Unsupported`]。
/// `service` 是钥匙串里的服务名：同步密钥用 [`SERVICE`]，API Key 用 `spext::secrets::SERVICE`。
pub struct KeyringStore {
    service: &'static str,
}

impl KeyringStore {
    pub const fn new(service: &'static str) -> Self {
        Self { service }
    }
}

#[cfg(any(target_os = "macos", windows))]
impl SecretStore for KeyringStore {
    fn get(&self, account: &str) -> Result<Option<String>, SecretError> {
        let entry = keyring::Entry::new(self.service, account).map_err(failed)?;
        match entry.get_password() {
            Ok(s) => Ok(Some(s)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(failed(e)),
        }
    }

    fn set(&self, account: &str, secret: &str) -> Result<(), SecretError> {
        keyring::Entry::new(self.service, account)
            .and_then(|e| e.set_password(secret))
            .map_err(failed)
    }

    fn delete(&self, account: &str) -> Result<(), SecretError> {
        let entry = keyring::Entry::new(self.service, account).map_err(failed)?;
        match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(failed(e)),
        }
    }
}

#[cfg(any(target_os = "macos", windows))]
fn failed(e: keyring::Error) -> SecretError {
    // keyring 的错误信息不含密钥本身
    SecretError::Failed(e.to_string())
}

#[cfg(not(any(target_os = "macos", windows)))]
impl SecretStore for KeyringStore {
    fn get(&self, _account: &str) -> Result<Option<String>, SecretError> {
        Err(SecretError::Unsupported)
    }

    fn set(&self, _account: &str, _secret: &str) -> Result<(), SecretError> {
        Err(SecretError::Unsupported)
    }

    fn delete(&self, _account: &str) -> Result<(), SecretError> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_store_round_trips_and_can_fail_reads() {
        let s = MemoryStore::default();
        assert_eq!(s.get("a").unwrap(), None);
        s.set("a", "k").unwrap();
        assert_eq!(s.get("a").unwrap().as_deref(), Some("k"));
        s.fail_reads
            .store(true, std::sync::atomic::Ordering::SeqCst);
        assert!(s.get("a").is_err());
        s.delete("a").unwrap();
        s.delete("a").unwrap();
        assert!(s.is_empty());
    }
}
