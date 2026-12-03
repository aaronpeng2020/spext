//! 模型下载镜像。
//!
//! 模型从 Hugging Face 下载，中国大陆访问不了 huggingface.co。用户可以在设置里填一个
//! 和 Hugging Face 下载地址兼容的镜像（例如 hf-mirror.com，文件地址是
//! `{镜像}/{仓库}/resolve/{版本}/{文件名}`），下载就先走镜像；不填就是官方地址，默认不变。
//!
//! 走的是上游已有的「镜像兜底」下载器（`ModelManager::download_from_mirror`）：可续传、
//! 跟随跳转、按编进程序的模型目录校验 sha256，所以镜像不可信也装不进错的文件。
//! 镜像下载失败时回到上游原来的流程（Hugging Face，再兜底 blob.handy.computer）。
//!
//! 没有改 hf-hub 的 endpoint：hf-mirror.com 对境外访问会 308 跳回 huggingface.co，
//! hf-hub 取元数据时不跟随跨域跳转，会直接失败；直链下载跟随跳转，境内境外都能用。
//!
//! 设置存在同一个设置文件里的独立键 `spext_model_mirror` 下，不改上游的 `AppSettings`。

use crate::catalog::MirrorFile;
use log::warn;
use tauri::AppHandle;
use tauri_plugin_store::StoreExt;

/// 设置页里「使用 hf-mirror.com」的预设地址。
pub const HF_MIRROR: &str = "https://hf-mirror.com";

const STORE_KEY: &str = "spext_model_mirror";

fn store(app: &AppHandle) -> Result<std::sync::Arc<tauri_plugin_store::Store<tauri::Wry>>, String> {
    app.store(crate::portable::store_path(
        crate::settings::SETTINGS_STORE_PATH,
    ))
    .map_err(|e| format!("Failed to open settings store: {e}"))
}

/// 当前设置的镜像地址；`None` 表示用 Hugging Face 官方地址。
pub fn model_mirror(app: &AppHandle) -> Option<String> {
    let value = store(app).ok()?.get(STORE_KEY)?;
    value
        .as_str()
        .and_then(|s| normalize_mirror(s).ok().flatten())
}

/// 检查并规范化用户填的地址：去掉首尾空白和末尾的 `/`；空串表示不用镜像。
/// 只接受 http(s) 地址，不能带查询串或片段（hf-hub 直接在后面拼路径）。
pub fn normalize_mirror(input: &str) -> Result<Option<String>, String> {
    let trimmed = input.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return Ok(None);
    }
    let rest = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))
        .ok_or_else(|| "The mirror address must start with https:// or http://".to_string())?;
    let host = rest.split('/').next().unwrap_or("");
    if host.is_empty()
        || rest.contains(char::is_whitespace)
        || rest.contains('?')
        || rest.contains('#')
    {
        return Err("Not a valid mirror address".to_string());
    }
    Ok(Some(trimmed.to_string()))
}

/// 镜像上这个文件的地址：`{镜像}/{仓库}/resolve/{版本}/{文件名}`。
pub fn mirror_url(mirror: &str, repo_id: &str, revision: &str, filename: &str) -> String {
    format!("{mirror}/{repo_id}/resolve/{revision}/{filename}")
}

/// 设置了镜像时，这次下载要先试的镜像文件。哈希和大小取自上游给这个文件列的兜底镜像
/// （来自模型目录）；没有兜底的文件（不在目录里的自定义模型）没有哈希可校验，不走镜像。
pub fn mirror_file(
    app: &AppHandle,
    repo_id: &str,
    revision: &str,
    filename: &str,
    fallbacks: &[MirrorFile],
) -> Option<MirrorFile> {
    let mirror = model_mirror(app)?;
    let known = fallbacks.first()?;
    Some(MirrorFile {
        url: mirror_url(&mirror, repo_id, revision, filename),
        sha256: known.sha256.clone(),
        size_bytes: known.size_bytes,
    })
}

#[tauri::command]
#[specta::specta]
pub fn get_model_mirror(app: AppHandle) -> Option<String> {
    model_mirror(&app)
}

/// 保存镜像地址，返回规范化后的值；传 `None` 或空串恢复官方地址。
#[tauri::command]
#[specta::specta]
pub fn set_model_mirror(app: AppHandle, mirror: Option<String>) -> Result<Option<String>, String> {
    let normalized = normalize_mirror(mirror.as_deref().unwrap_or(""))?;
    let store = store(&app)?;
    match &normalized {
        Some(url) => store.set(STORE_KEY, serde_json::Value::String(url.clone())),
        None => {
            store.delete(STORE_KEY);
        }
    }
    if let Err(e) = store.save() {
        warn!("Failed to save model mirror setting: {e}");
    }
    Ok(normalized)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_mirror_addresses() {
        assert_eq!(normalize_mirror("").unwrap(), None);
        assert_eq!(normalize_mirror("   ").unwrap(), None);
        assert_eq!(
            normalize_mirror(" https://hf-mirror.com/ ").unwrap(),
            Some("https://hf-mirror.com".to_string())
        );
        assert_eq!(
            normalize_mirror("http://10.0.0.2:8080/hf").unwrap(),
            Some("http://10.0.0.2:8080/hf".to_string())
        );
        assert!(normalize_mirror("hf-mirror.com").is_err());
        assert!(normalize_mirror("ftp://hf-mirror.com").is_err());
        assert!(normalize_mirror("https://").is_err());
        assert!(normalize_mirror("https://a.com/?x=1").is_err());
        assert!(normalize_mirror("https://a b.com").is_err());
    }

    #[test]
    fn builds_hf_style_file_urls() {
        assert_eq!(
            mirror_url(
                HF_MIRROR,
                "handy-computer/Qwen3-ASR-0.6B-gguf",
                "e4e1",
                "a.gguf"
            ),
            "https://hf-mirror.com/handy-computer/Qwen3-ASR-0.6B-gguf/resolve/e4e1/a.gguf"
        );
    }
}
