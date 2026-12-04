//! API Key 存系统的安全存储，不放设置文件（M7）。
//!
//! Handy 把 LLM 服务商的 Key（`post_process_api_keys`）明文存在设置文件 `settings_store.json` 里，
//! SPEXT 的线上识别（`spext_asr.api_keys`）也照着这么存。现在改成：
//!
//! - 全部 Key 放在**一个**安全存储条目里（macOS 钥匙串 / Windows 凭据管理器，服务名 [`SERVICE`]、
//!   账户名 [`ACCOUNT`]，内容是 `{"llm:<服务商>": Key, "asr:<服务商>": Key}` 的 JSON）。只用一个条目，
//!   是因为临时签名的构建每次更新后读钥匙串都可能弹框，一个条目只弹一次。
//! - 设置文件里同一个位置留空串（占位，表示「这个服务商的 Key 在安全存储里」）。
//! - 读设置时（`settings::get_settings`、`asr::load`）把空串从安全存储补上，内存里和以前一样是完整的 Key，
//!   上游读 Key 的代码都不用改；写设置时（[`settings_for_disk`]）把非空的 Key 存进安全存储、写盘的副本换成空串。
//! - 老用户：设置文件里的明文 Key 第一次读设置时搬进安全存储（写进去成功才抹掉明文）。
//! - 删除只走显式的 [`forget`]（用户把 Key 清空、删掉服务商），空串从来不当作「删除」，
//!   这样任何读写顺序都不会误删安全存储里的 Key。
//! - 读不到安全存储（用户拒绝授权、钥匙串锁着、内容坏了）：不覆盖、不删除那个条目，Key 留空，
//!   报一次 notice 说明怎么恢复（允许访问后重启 SPEXT，或者重新填一次 Key）；这期间新填的 Key 照旧明文写进设置文件，不会丢，下次能读到时再搬走。
//! - 系统没有安全存储（Linux）：保持上游的行为，明文存设置文件。
//!
//! 测试里全局的保险箱用内存实现，**不碰真实的钥匙串**。

use std::collections::{BTreeMap, HashMap};
use std::sync::{Mutex, OnceLock};

use log::{info, warn};
use tauri::AppHandle;

use super::sync::secret::{KeyringStore, SecretError, SecretStore};
use crate::notices::{self, Notice, NoticeCode, NoticeSource};
use crate::settings::AppSettings;

/// 安全存储里的服务名（同步密钥用的是 `ai.spext.app.sync`）。
pub const SERVICE: &str = "ai.spext.app";
/// 账户名：全部 API Key 在这一个条目里。
pub const ACCOUNT: &str = "api-keys";

/// Handy 的 LLM 服务商的 Key。
pub const NS_LLM: &str = "llm";
/// SPEXT 线上识别服务商的 Key。
pub const NS_ASR: &str = "asr";

enum State {
    Unloaded,
    Loaded(BTreeMap<String, String>),
    /// 读不到（拒绝授权、内容坏了）。不自动重试：每次重试都可能弹框
    Failed(String),
    /// 这个系统没有安全存储：照旧明文存设置文件
    Unsupported,
}

/// 保险箱：一个安全存储条目 + 内存里的副本。
pub struct Vault {
    store: Box<dyn SecretStore>,
    state: Mutex<State>,
    /// 上一次没能处理的错误（给 notice 用）；报过就清掉
    pending_error: Mutex<Option<String>>,
}

fn slot(ns: &str, id: &str) -> String {
    format!("{ns}:{id}")
}

impl Vault {
    pub fn new(store: Box<dyn SecretStore>) -> Self {
        Self {
            store,
            state: Mutex::new(State::Unloaded),
            pending_error: Mutex::new(None),
        }
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn note_error(&self, e: String) {
        warn!("API keys: {e}");
        *self.pending_error.lock().unwrap_or_else(|e| e.into_inner()) = Some(e);
    }

    /// 取出还没报过的错误。
    pub fn take_error(&self) -> Option<String> {
        self.pending_error
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
    }

    /// 第一次用到时读一次安全存储。
    fn ensure_loaded(&self, state: &mut State) {
        if !matches!(state, State::Unloaded) {
            return;
        }
        *state = match self.store.get(ACCOUNT) {
            Ok(None) => State::Loaded(BTreeMap::new()),
            Ok(Some(json)) => match serde_json::from_str(&json) {
                Ok(map) => State::Loaded(map),
                Err(e) => {
                    let msg = format!("stored API keys are unreadable ({e}); left untouched");
                    self.note_error(msg.clone());
                    State::Failed(msg)
                }
            },
            Err(SecretError::Unsupported) => State::Unsupported,
            Err(e) => {
                self.note_error(e.to_string());
                State::Failed(e.to_string())
            }
        };
    }

    fn persist(&self, map: &BTreeMap<String, String>) -> Result<(), String> {
        let result = if map.is_empty() {
            self.store.delete(ACCOUNT)
        } else {
            let json = serde_json::to_string(map).map_err(|e| e.to_string())?;
            self.store.set(ACCOUNT, &json)
        };
        result.map_err(|e| e.to_string())
    }

    /// 安全存储能用（读到了、或者还是空的）。
    pub fn available(&self) -> bool {
        let mut state = self.state();
        self.ensure_loaded(&mut state);
        matches!(*state, State::Loaded(_))
    }

    /// 读设置后调用：`keys` 里值为空串的，从安全存储补上。非空的（老版本的明文、读不到安全存储时新填的）
    /// 不动，留给 [`Vault::stash`] 搬进去。只补 `keys` 里已有的服务商。
    pub fn fill(&self, ns: &str, keys: &mut HashMap<String, String>) {
        let mut state = self.state();
        self.ensure_loaded(&mut state);
        let State::Loaded(map) = &*state else {
            return;
        };
        for (id, value) in keys.iter_mut() {
            if value.trim().is_empty() {
                if let Some(saved) = map.get(&slot(ns, id)) {
                    value.clone_from(saved);
                }
            }
        }
    }

    /// 写设置前调用：返回写盘用的 Key 表。非空的 Key 存进安全存储（和已存的一样就不写），
    /// 副本里换成空串；存不进去的保留明文，不丢。
    pub fn stash(&self, ns: &str, keys: &HashMap<String, String>) -> HashMap<String, String> {
        let mut state = self.state();
        self.ensure_loaded(&mut state);
        let State::Loaded(map) = &mut *state else {
            // 读不到或没有安全存储：照旧写明文
            return keys.clone();
        };
        let mut next = map.clone();
        for (id, value) in keys {
            let value = value.trim();
            if !value.is_empty() {
                next.insert(slot(ns, id), value.to_string());
            }
        }
        if next != *map {
            if let Err(e) = self.persist(&next) {
                self.note_error(format!("saving API keys failed: {e}"));
                return keys.clone();
            }
            let moved = next.len().saturating_sub(map.len());
            if moved > 0 {
                info!("API keys: moved {moved} key(s) into secure storage");
            }
            *map = next;
        }
        keys.keys().map(|id| (id.clone(), String::new())).collect()
    }

    /// 用户清空了 Key 或删了服务商：从安全存储里删掉。读不到安全存储时返回错误（什么也不删）。
    pub fn forget(&self, ns: &str, id: &str) -> Result<(), String> {
        let mut state = self.state();
        self.ensure_loaded(&mut state);
        match &mut *state {
            State::Loaded(map) => {
                if !map.contains_key(&slot(ns, id)) {
                    return Ok(());
                }
                let mut next = map.clone();
                next.remove(&slot(ns, id));
                self.persist(&next)?;
                *map = next;
                Ok(())
            }
            State::Unsupported => Ok(()),
            State::Failed(e) => Err(e.clone()),
            State::Unloaded => Ok(()),
        }
    }

    /// 读失败后重新读（测试用；应用里重启后自然会重读，见 notice 的说明）。
    #[cfg(test)]
    pub fn retry(&self) {
        let mut state = self.state();
        if matches!(*state, State::Failed(_)) {
            *state = State::Unloaded;
        }
    }
}

/// 应用用的保险箱。测试里是内存实现，不碰真实的钥匙串。
fn vault() -> &'static Vault {
    static VAULT: OnceLock<Vault> = OnceLock::new();
    VAULT.get_or_init(|| Vault::new(default_store()))
}

#[cfg(not(test))]
fn default_store() -> Box<dyn SecretStore> {
    Box::new(KeyringStore::new(SERVICE))
}

#[cfg(test)]
fn default_store() -> Box<dyn SecretStore> {
    let _ = KeyringStore::new(SERVICE);
    Box::new(super::sync::secret::MemoryStore::default())
}

// ---------------------------------------------------------------------------
// 接到 Handy 的设置（settings.rs 里的调用点）
// ---------------------------------------------------------------------------

/// 设置写盘用的 JSON：API Key 换成空串（Key 存进安全存储）。替换上游的 `serde_json::to_value(&settings)`。
pub(crate) fn settings_for_disk(settings: &AppSettings) -> serde_json::Value {
    let mut copy = settings.clone();
    *copy.post_process_api_keys = vault().stash(NS_LLM, &settings.post_process_api_keys);
    serde_json::to_value(&copy).expect("settings serialize to JSON")
}

/// 读设置的最后一步：从安全存储补上 Key。返回 `true` 表示设置文件里还有明文 Key、要再写一次盘（迁移）。
pub(crate) fn fill_settings(app: &AppHandle, settings: &mut AppSettings) -> bool {
    let plaintext = settings
        .post_process_api_keys
        .values()
        .any(|v| !v.trim().is_empty());
    vault().fill(NS_LLM, &mut settings.post_process_api_keys);
    report(app);
    plaintext && vault().available()
}

/// 用户把某个 LLM 服务商的 Key 清空了。
pub(crate) fn forget_llm_key(provider_id: &str) {
    if let Err(e) = vault().forget(NS_LLM, provider_id) {
        warn!("API keys: could not remove the key of {provider_id}: {e}");
    }
}

// ---------------------------------------------------------------------------
// SPEXT 自己的设置（线上识别）
// ---------------------------------------------------------------------------

/// 线上识别：读设置后补上 Key。返回 `true` 表示还有明文要搬。
pub(crate) fn fill_asr(keys: &mut HashMap<String, String>) -> bool {
    let plaintext = keys.values().any(|v| !v.trim().is_empty());
    vault().fill(NS_ASR, keys);
    plaintext && vault().available()
}

/// 线上识别：写盘用的 Key 表。
pub(crate) fn stash_asr(keys: &HashMap<String, String>) -> HashMap<String, String> {
    vault().stash(NS_ASR, keys)
}

/// 线上识别：删掉某个服务商的 Key。
pub(crate) fn forget_asr_key(id: &str) {
    if let Err(e) = vault().forget(NS_ASR, id) {
        warn!("API keys: could not remove the key of {id}: {e}");
    }
}

/// 有没报过的错误就报一次 notice（读不到安全存储、存不进去）。
fn report(app: &AppHandle) {
    if let Some(detail) = vault().take_error() {
        notices::raise(
            app,
            Notice::new(NoticeCode::ApiKeysUnavailable, NoticeSource::Model).with_detail(detail),
        );
    }
}

/// 托盘菜单里的标题（同 `spext::sync::tray_title` 的做法，不改上游的翻译文件）。
pub fn tray_title(strings: &crate::tray_i18n::TrayStrings) -> &'static str {
    let chinese = ["zh", "zh-TW"].into_iter().any(|locale| {
        crate::tray_i18n::get_tray_translations(Some(locale.to_string())).transcription_failed_title
            == strings.transcription_failed_title
    });
    if chinese {
        "读不到 API Key"
    } else {
        "API Keys Unavailable"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spext::sync::secret::MemoryStore;
    use std::sync::atomic::Ordering;
    use std::sync::Arc;

    /// 测试用：能看到里面存了什么、能模拟读失败的内存存储。
    #[derive(Clone, Default)]
    struct Shared(Arc<MemoryStore>);

    impl SecretStore for Shared {
        fn get(&self, account: &str) -> Result<Option<String>, SecretError> {
            self.0.get(account)
        }
        fn set(&self, account: &str, secret: &str) -> Result<(), SecretError> {
            self.0.set(account, secret)
        }
        fn delete(&self, account: &str) -> Result<(), SecretError> {
            self.0.delete(account)
        }
    }

    struct Unsupported;
    impl SecretStore for Unsupported {
        fn get(&self, _: &str) -> Result<Option<String>, SecretError> {
            Err(SecretError::Unsupported)
        }
        fn set(&self, _: &str, _: &str) -> Result<(), SecretError> {
            Err(SecretError::Unsupported)
        }
        fn delete(&self, _: &str) -> Result<(), SecretError> {
            Ok(())
        }
    }

    fn keys(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    fn stored(s: &Shared) -> BTreeMap<String, String> {
        s.0.get(ACCOUNT)
            .unwrap()
            .map(|j| serde_json::from_str(&j).unwrap())
            .unwrap_or_default()
    }

    #[test]
    fn migrates_plaintext_and_fills_it_back() {
        let s = Shared::default();
        let v = Vault::new(Box::new(s.clone()));
        // 老版本的设置文件：openai 有明文 Key
        let mut file = keys(&[("openai", "sk-old"), ("groq", "")]);
        v.fill(NS_LLM, &mut file);
        assert_eq!(file["openai"], "sk-old");
        let disk = v.stash(NS_LLM, &file);
        assert_eq!(disk, keys(&[("openai", ""), ("groq", "")]));
        assert_eq!(stored(&s)["llm:openai"], "sk-old");
        assert_eq!(s.0.len(), 1, "all keys live in one entry");

        // 重启：从设置文件（只有空串）读出来，补上
        let v2 = Vault::new(Box::new(s.clone()));
        let mut file = disk;
        v2.fill(NS_LLM, &mut file);
        assert_eq!(file["openai"], "sk-old");
        assert_eq!(file["groq"], "");
    }

    #[test]
    fn empty_string_never_deletes() {
        let s = Shared::default();
        s.0.set(ACCOUNT, r#"{"llm:openai":"sk-1"}"#).unwrap();
        let v = Vault::new(Box::new(s.clone()));
        // 没补过 Key 的设置（全是空串）写盘：不能把安全存储里的 Key 当成被清空
        let disk = v.stash(NS_LLM, &keys(&[("openai", "")]));
        assert_eq!(disk["openai"], "");
        assert_eq!(stored(&s)["llm:openai"], "sk-1");
        // 显式删除才删
        v.forget(NS_LLM, "openai").unwrap();
        assert!(s.0.get(ACCOUNT).unwrap().is_none());
    }

    #[test]
    fn namespaces_do_not_collide_and_updates_overwrite() {
        let s = Shared::default();
        let v = Vault::new(Box::new(s.clone()));
        v.stash(NS_LLM, &keys(&[("openai", "a")]));
        v.stash(NS_ASR, &keys(&[("openai", "b")]));
        v.stash(NS_LLM, &keys(&[("openai", " c ")]));
        let m = stored(&s);
        assert_eq!(m["llm:openai"], "c");
        assert_eq!(m["asr:openai"], "b");
        v.forget(NS_ASR, "openai").unwrap();
        assert!(!stored(&s).contains_key("asr:openai"));
        assert_eq!(stored(&s)["llm:openai"], "c");
    }

    #[test]
    fn read_failure_keeps_everything_and_reports_once() {
        let s = Shared::default();
        s.0.set(ACCOUNT, r#"{"llm:openai":"sk-1"}"#).unwrap();
        s.0.fail_reads.store(true, Ordering::SeqCst);
        let v = Vault::new(Box::new(s.clone()));

        let mut file = keys(&[("openai", ""), ("groq", "gsk-new")]);
        v.fill(NS_LLM, &mut file);
        assert_eq!(file["openai"], "", "can't read: stays empty");
        assert!(!v.available());
        assert!(v.take_error().is_some());
        assert!(v.take_error().is_none(), "reported once");

        // 读不到时新填的 Key 照旧明文写盘，安全存储里的不动
        let disk = v.stash(NS_LLM, &file);
        assert_eq!(disk["groq"], "gsk-new");
        assert!(v.forget(NS_LLM, "openai").is_err());
        s.0.fail_reads.store(false, Ordering::SeqCst);
        assert_eq!(
            stored(&s),
            BTreeMap::from([("llm:openai".into(), "sk-1".into())])
        );

        // 用户允许了访问、点了重试：明文搬进去，原来的还在
        v.retry();
        let mut file = disk;
        v.fill(NS_LLM, &mut file);
        assert_eq!(file["openai"], "sk-1");
        assert_eq!(v.stash(NS_LLM, &file)["groq"], "");
        assert_eq!(stored(&s)["llm:groq"], "gsk-new");
        assert_eq!(stored(&s)["llm:openai"], "sk-1");
    }

    #[test]
    fn corrupt_entry_is_left_alone() {
        let s = Shared::default();
        s.0.set(ACCOUNT, "not json").unwrap();
        let v = Vault::new(Box::new(s.clone()));
        let disk = v.stash(NS_LLM, &keys(&[("openai", "sk")]));
        assert_eq!(disk["openai"], "sk", "kept in plaintext rather than lost");
        assert_eq!(s.0.get(ACCOUNT).unwrap().as_deref(), Some("not json"));
        assert!(v.take_error().is_some());
    }

    #[test]
    fn without_secure_storage_behaves_like_upstream() {
        let v = Vault::new(Box::new(Unsupported));
        let mut file = keys(&[("openai", "sk")]);
        v.fill(NS_LLM, &mut file);
        assert_eq!(v.stash(NS_LLM, &file)["openai"], "sk");
        assert!(v.take_error().is_none(), "no notice on Linux");
        assert!(v.forget(NS_LLM, "openai").is_ok());
    }

    #[test]
    fn settings_on_disk_have_no_keys() {
        // 全局保险箱在测试里是内存实现
        let mut settings = crate::settings::get_default_settings();
        settings
            .post_process_api_keys
            .insert("openai".into(), "sk-secret-123".into());
        let disk = settings_for_disk(&settings);
        let text = disk.to_string();
        assert!(!text.contains("sk-secret-123"), "{text}");
        assert_eq!(disk["post_process_api_keys"]["openai"], "");
        let mut back: AppSettings = serde_json::from_value(disk).unwrap();
        vault().fill(NS_LLM, &mut back.post_process_api_keys);
        assert_eq!(back.post_process_api_keys["openai"], "sk-secret-123");
    }
}
