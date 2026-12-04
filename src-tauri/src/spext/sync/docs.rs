//! 模式和提示词接进同步（引擎的 `DocProvider`）。同步哪些字段、远端来的怎么并进本机，都是这里的纯函数；
//! 读写设置文件的部分由应用实现 [`AppData`]（`init` 里用 `AppHandle` 做，测试里用内存的），这里不持有 `AppHandle`。
//!
//! - 模式同步：名称、是否后处理、提示词 id、翻译目标语言。
//!   不同步：启用开关、触发方式、识别方式（指向本机的模型或本机配了密钥的服务商）、快捷键（在 Handy 的 `bindings` 里）、
//!   `updated_at`（引擎自己管版本）。
//! - 提示词（Handy 的 `post_process_prompts`）：名称、内容整条同步。

use crate::settings::LLMPrompt;
use crate::spext::modes::{Mode, MAX_NAME_CHARS};
use serde_json::{json, Value};
use spext_sync::docs::DocProvider;

pub const MODE: &str = "mode";
pub const PROMPT: &str = "prompt";

/// 提示词内容最多多少字符（远端来的超长内容截断，免得设置文件被撑大）。
const MAX_PROMPT_CHARS: usize = 20_000;

/// 应用里模式和提示词的读写。
pub trait AppData: Send {
    fn modes(&self) -> Result<Vec<Mode>, String>;
    fn set_modes(&mut self, modes: Vec<Mode>) -> Result<(), String>;
    fn prompts(&self) -> Result<Vec<LLMPrompt>, String>;
    fn set_prompts(&mut self, prompts: Vec<LLMPrompt>) -> Result<(), String>;
}

/// 远端来的 id 只收这种：字母数字、`_`、`-`，1～80 个字符（模式 id 同时是 Handy 的 binding id）。
pub fn valid_id(id: &str) -> bool {
    (1..=80).contains(&id.len())
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

fn truncate(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}

fn opt_str(v: &Value, key: &str) -> Option<String> {
    v.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| truncate(s, 200))
}

/// 模式里要同步的部分。
pub fn mode_doc(m: &Mode) -> Value {
    json!({
        "name": m.name,
        "post_process": m.post_process,
        "prompt_id": m.prompt_id,
        "target_language": m.target_language,
    })
}

/// 把远端的一条模式并进本机的列表：有同 id 的只改同步的字段（启用、触发方式、识别方式保留本机的），
/// 没有的加在最后（启用、跟随全局的触发方式和识别方式，没有快捷键）。返回是否改了。
pub fn put_mode(modes: &mut Vec<Mode>, id: &str, doc: &Value, now: i64) -> bool {
    if !valid_id(id) {
        return false;
    }
    let name = doc
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| truncate(s, MAX_NAME_CHARS))
        .unwrap_or_else(|| id.to_string());
    let post_process = doc
        .get("post_process")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let prompt_id = opt_str(doc, "prompt_id").filter(|p| valid_id(p));
    let target_language = opt_str(doc, "target_language").and_then(|t| {
        crate::spext::translate::normalize_target(Some(&t))
            .ok()
            .flatten()
    });
    if let Some(m) = modes.iter_mut().find(|m| m.id == id) {
        let changed = m.name != name
            || m.post_process != post_process
            || m.prompt_id != prompt_id
            || m.target_language != target_language;
        if changed {
            m.name = name;
            m.post_process = post_process;
            m.prompt_id = prompt_id;
            m.target_language = target_language;
            m.updated_at = now;
        }
        return changed;
    }
    modes.push(Mode {
        id: id.to_string(),
        name,
        enabled: true,
        activation: None,
        model: None,
        post_process,
        prompt_id,
        target_language,
        updated_at: now,
    });
    true
}

/// 远端删掉了一个模式。最后一个模式不删（应用至少要有一个）。返回是否删了。
pub fn remove_mode(modes: &mut Vec<Mode>, id: &str) -> bool {
    if modes.len() <= 1 {
        return false;
    }
    let before = modes.len();
    modes.retain(|m| m.id != id);
    modes.len() != before
}

pub fn prompt_doc(p: &LLMPrompt) -> Value {
    json!({ "name": p.name, "prompt": p.prompt })
}

pub fn put_prompt(prompts: &mut Vec<LLMPrompt>, id: &str, doc: &Value) -> bool {
    if !valid_id(id) {
        return false;
    }
    let name = doc
        .get("name")
        .and_then(Value::as_str)
        .map(|s| truncate(s.trim(), 200))
        .unwrap_or_default();
    let prompt = doc
        .get("prompt")
        .and_then(Value::as_str)
        .map(|s| truncate(s, MAX_PROMPT_CHARS))
        .unwrap_or_default();
    if let Some(p) = prompts.iter_mut().find(|p| p.id == id) {
        let changed = p.name != name || p.prompt != prompt;
        p.name = name;
        p.prompt = prompt;
        return changed;
    }
    prompts.push(LLMPrompt {
        id: id.to_string(),
        name,
        prompt,
    });
    true
}

pub fn remove_prompt(prompts: &mut Vec<LLMPrompt>, id: &str) -> bool {
    let before = prompts.len();
    prompts.retain(|p| p.id != id);
    prompts.len() != before
}

/// 引擎用的 `DocProvider`。
pub struct AppDocs<A: AppData>(pub A);

impl<A: AppData> DocProvider for AppDocs<A> {
    fn collections(&self) -> Vec<&'static str> {
        vec![MODE, PROMPT]
    }

    fn list(&self, coll: &str) -> Result<Vec<(String, Value)>, String> {
        match coll {
            MODE => Ok(self
                .0
                .modes()?
                .iter()
                .map(|m| (m.id.clone(), mode_doc(m)))
                .collect()),
            PROMPT => Ok(self
                .0
                .prompts()?
                .iter()
                .map(|p| (p.id.clone(), prompt_doc(p)))
                .collect()),
            _ => Ok(vec![]),
        }
    }

    fn put(&mut self, coll: &str, key: &str, value: &Value) -> Result<(), String> {
        match coll {
            MODE => {
                let mut modes = self.0.modes()?;
                if put_mode(
                    &mut modes,
                    key,
                    value,
                    chrono::Utc::now().timestamp_millis(),
                ) {
                    self.0.set_modes(modes)?;
                }
            }
            PROMPT => {
                let mut prompts = self.0.prompts()?;
                if put_prompt(&mut prompts, key, value) {
                    self.0.set_prompts(prompts)?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn remove(&mut self, coll: &str, key: &str) -> Result<(), String> {
        match coll {
            MODE => {
                let mut modes = self.0.modes()?;
                if remove_mode(&mut modes, key) {
                    self.0.set_modes(modes)?;
                }
            }
            PROMPT => {
                let mut prompts = self.0.prompts()?;
                if remove_prompt(&mut prompts, key) {
                    self.0.set_prompts(prompts)?;
                }
            }
            _ => {}
        }
        Ok(())
    }
}

/// 放在内存里的模式和提示词（测试里当一台设备的设置文件）。
#[derive(Clone, Default)]
pub struct MemoryData(pub std::sync::Arc<std::sync::Mutex<(Vec<Mode>, Vec<LLMPrompt>)>>);

impl AppData for MemoryData {
    fn modes(&self) -> Result<Vec<Mode>, String> {
        Ok(self.0.lock().map_err(|e| e.to_string())?.0.clone())
    }
    fn set_modes(&mut self, modes: Vec<Mode>) -> Result<(), String> {
        self.0.lock().map_err(|e| e.to_string())?.0 = modes;
        Ok(())
    }
    fn prompts(&self) -> Result<Vec<LLMPrompt>, String> {
        Ok(self.0.lock().map_err(|e| e.to_string())?.1.clone())
    }
    fn set_prompts(&mut self, prompts: Vec<LLMPrompt>) -> Result<(), String> {
        self.0.lock().map_err(|e| e.to_string())?.1 = prompts;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::ShortcutActivation;

    fn mode(id: &str, name: &str) -> Mode {
        Mode {
            id: id.into(),
            name: name.into(),
            enabled: true,
            activation: None,
            model: None,
            post_process: false,
            prompt_id: None,
            target_language: None,
            updated_at: 1,
        }
    }

    #[test]
    fn device_specific_fields_are_not_synced_or_overwritten() {
        let mut local = mode("mode_a", "A");
        local.enabled = false;
        local.activation = Some(ShortcutActivation::Toggle);
        local.model = Some("local".into());
        let mut remote = mode("mode_a", "A 改名");
        remote.post_process = true;
        remote.prompt_id = Some("default_improve_transcriptions".into());
        remote.model = Some("online:x".into());
        let doc = mode_doc(&remote);
        assert!(doc.get("enabled").is_none() && doc.get("model").is_none());
        assert!(doc.get("activation").is_none() && doc.get("updated_at").is_none());
        let mut modes = vec![local];
        assert!(put_mode(&mut modes, "mode_a", &doc, 5));
        let m = &modes[0];
        assert_eq!(m.name, "A 改名");
        assert!(m.post_process);
        assert_eq!(
            m.prompt_id.as_deref(),
            Some("default_improve_transcriptions")
        );
        // 本机的保留
        assert!(!m.enabled);
        assert_eq!(m.activation, Some(ShortcutActivation::Toggle));
        assert_eq!(m.model.as_deref(), Some("local"));
        // 一样的再来一次：没有改动
        assert!(!put_mode(&mut modes, "mode_a", &doc, 6));
        assert_eq!(modes[0].updated_at, 5);
    }

    #[test]
    fn new_remote_modes_are_appended_and_bad_input_is_refused() {
        let mut modes = vec![mode("transcribe", "听写")];
        let doc = json!({"name": "x".repeat(100), "post_process": true, "target_language": "en"});
        assert!(put_mode(&mut modes, "mode_new", &doc, 9));
        assert_eq!(modes.len(), 2);
        assert_eq!(modes[1].name.chars().count(), MAX_NAME_CHARS);
        assert_eq!(modes[1].target_language.as_deref(), Some("en"));
        assert!(modes[1].model.is_none() && modes[1].enabled);
        // id 不合法（会变成 Handy 的 binding id）的不收
        assert!(!put_mode(&mut modes, "../x", &doc, 9));
        assert!(!put_mode(&mut modes, "", &doc, 9));
        assert_eq!(modes.len(), 2);
        // 最后一个模式不删
        assert!(remove_mode(&mut modes, "mode_new"));
        assert!(!remove_mode(&mut modes, "transcribe"));
        assert_eq!(modes.len(), 1);
    }

    #[test]
    fn prompts_round_trip() {
        let mut data = AppDocs(MemoryData::default());
        data.put(
            PROMPT,
            "p1",
            &json!({"name": "润色", "prompt": "改一改 ${output}"}),
        )
        .unwrap();
        let listed = data.list(PROMPT).unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].1["prompt"], "改一改 ${output}");
        data.remove(PROMPT, "p1").unwrap();
        assert!(data.list(PROMPT).unwrap().is_empty());
    }
}
