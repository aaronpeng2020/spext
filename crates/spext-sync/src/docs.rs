//! 不在 SQLite 里的数据（模式、提示词，在应用的设置里）：应用实现 [`DocProvider`]，引擎每次同步时扫一遍，
//! 和上次的哈希比较找出改动。数量很少（几十条），全扫不费事。

use serde_json::Value;

/// 模式、提示词这类「一条 JSON」的数据。
pub trait DocProvider: Send {
    /// 管哪些集合（例如 `["mode", "prompt"]`）
    fn collections(&self) -> Vec<&'static str>;
    /// 列出一个集合里的全部，只含要同步的字段（快捷键、触发方式这类各端不同的字段不要放进来）
    fn list(&self, coll: &str) -> Result<Vec<(String, Value)>, String>;
    /// 写入一条远端来的（保留本机那些不同步的字段）
    fn put(&mut self, coll: &str, key: &str, value: &Value) -> Result<(), String>;
    /// 删除一条
    fn remove(&mut self, coll: &str, key: &str) -> Result<(), String>;
}

/// 哈希（serde_json 的对象键是排好序的，同样的内容序列化结果一样）。
pub fn hash(v: &Value) -> String {
    use sha2::{Digest, Sha256};
    crate::key::hex(&Sha256::digest(v.to_string().as_bytes()))
}

/// 测试用：放在内存里的文档。
#[derive(Debug, Default, Clone)]
pub struct MemoryDocs {
    pub items: std::collections::BTreeMap<(String, String), Value>,
}

impl DocProvider for MemoryDocs {
    fn collections(&self) -> Vec<&'static str> {
        vec!["mode", "prompt"]
    }
    fn list(&self, coll: &str) -> Result<Vec<(String, Value)>, String> {
        Ok(self
            .items
            .iter()
            .filter(|((c, _), _)| c == coll)
            .map(|((_, k), v)| (k.clone(), v.clone()))
            .collect())
    }
    fn put(&mut self, coll: &str, key: &str, value: &Value) -> Result<(), String> {
        self.items
            .insert((coll.to_string(), key.to_string()), value.clone());
        Ok(())
    }
    fn remove(&mut self, coll: &str, key: &str) -> Result<(), String> {
        self.items.remove(&(coll.to_string(), key.to_string()));
        Ok(())
    }
}

/// 共享的 [`MemoryDocs`]（测试里从外面改它）。
#[derive(Debug, Default, Clone)]
pub struct SharedDocs(pub std::sync::Arc<std::sync::Mutex<MemoryDocs>>);

impl DocProvider for SharedDocs {
    fn collections(&self) -> Vec<&'static str> {
        vec!["mode", "prompt"]
    }
    fn list(&self, coll: &str) -> Result<Vec<(String, Value)>, String> {
        self.0.lock().map_err(|e| e.to_string())?.list(coll)
    }
    fn put(&mut self, coll: &str, key: &str, value: &Value) -> Result<(), String> {
        self.0
            .lock()
            .map_err(|e| e.to_string())?
            .put(coll, key, value)
    }
    fn remove(&mut self, coll: &str, key: &str) -> Result<(), String> {
        self.0.lock().map_err(|e| e.to_string())?.remove(coll, key)
    }
}
