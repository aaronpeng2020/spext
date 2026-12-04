//! 多端同步接进桌面应用（M5 工作包 2，设计见 docs/m5.md「工作包 2」）。
//!
//! - 同步引擎在 `crates/spext-sync`；这里是应用这边：后台线程和调度（`service.rs`）、密钥存取（`secret.rs`）、
//!   模式和提示词（`docs.rs`）、设置（`settings.rs`）、给设置页的命令。
//! - 同步关着时（默认）不打开引擎：不建同步表和触发器、不联网，和以前完全一样。
//! - 测试能走到的代码（`service`、`docs`、`secret`）不持有 `AppHandle`：应用里的东西都在 [`init`] 里做成 [`AppHost`] 传进去。

pub mod docs;
pub mod secret;
pub mod service;
pub mod settings;
#[cfg(test)]
mod tests;

use crate::notices::{self, Notice, NoticeCode, NoticeSource};
use service::{
    CallResult, Config, DeviceItem, DiagnosticsView, Host, JoinPreviewView, PairingView, Reply,
    Request, RotationView, SyncErrorView, SyncHandle, SyncView,
};
use settings::{SyncSettings, STORE_KEY};
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use tauri::{AppHandle, Emitter};

/// 状态变了（给同步页）
pub const STATUS_EVENT: &str = "spext-sync-status";
/// 别的设备的改动合并进来了（集合名）：历史页、模式页刷新
pub const CHANGED_EVENT: &str = "spext-sync-changed";

static HANDLE: OnceLock<Arc<SyncHandle>> = OnceLock::new();

/// 本机在同步空间里的设备 id（历史页判断「来自别的设备」用）。
static DEVICE: Mutex<String> = Mutex::new(String::new());

fn handle() -> Option<&'static Arc<SyncHandle>> {
    HANDLE.get()
}

/// 启动时调用（`lib.rs` 的 `initialize_core_logic`，在历史和词库之后）。同步没开时只读一下设置。
pub fn init(app: &AppHandle) {
    let Ok(dir) = crate::portable::app_data_dir(app) else {
        log::warn!("Sync: no app data dir");
        return;
    };
    let host: Arc<dyn Host> = Arc::new(AppHost { app: app.clone() });
    let handle = SyncHandle::start(
        Config::new(&dir),
        host,
        Arc::new(secret::KeyringStore::new(secret::SERVICE)),
    );
    let _ = HANDLE.set(handle);
}

/// 应用退出时（`RunEvent::Exit`）：停下正在进行的同步，有待推送的再推一次，最多等 3 秒。
pub fn shutdown() {
    if let Some(h) = handle() {
        h.shutdown(Duration::from_secs(3));
    }
}

/// 本地有不在库里的改动（模式、提示词）：稍后同步。同步关着时什么都不做。
pub fn nudge() {
    if let Some(h) = handle() {
        h.nudge();
    }
}

/// 用户在历史面板删了一条（`managers/history.rs` 的 `delete_entry`）：到处都删。
/// 按条数 / 时间清理不要调（那是本机忘掉，不传播）。同步关着时什么都不做。
pub fn entry_deleted(conn: &rusqlite::Connection, file_name: &str) {
    if let Err(e) = spext_sync::hooks::entry_deleted(conn, file_name) {
        log::warn!("Sync: recording a deleted history entry failed: {e}");
    }
}

/// 这些历史条目里，哪些的同步记录是别的设备写的（录音不同步，历史页显示「来自别的设备」）。
pub(crate) fn remote_entries(
    conn: &rusqlite::Connection,
    file_names: &[String],
) -> BTreeSet<String> {
    let device = DEVICE.lock().map(|d| d.clone()).unwrap_or_default();
    remote_entries_in(conn, file_names, &device).unwrap_or_default()
}

pub(crate) fn remote_entries_in(
    conn: &rusqlite::Connection,
    file_names: &[String],
    device: &str,
) -> rusqlite::Result<BTreeSet<String>> {
    let mut out = BTreeSet::new();
    if device.is_empty() || file_names.is_empty() {
        return Ok(out);
    }
    let installed: bool = conn.query_row(
        "SELECT COUNT(*) > 0 FROM sqlite_master WHERE type = 'table' AND name = 'spext_sync_entry_ids'",
        [],
        |r| r.get(0),
    )?;
    if !installed {
        return Ok(out);
    }
    let mut stmt = conn.prepare_cached(
        "SELECT 1 FROM spext_sync_entry_ids i JOIN spext_sync_rows r ON r.coll = 'entry' AND r.key = i.id
         WHERE i.file_name = ?1 AND r.dev != ?2",
    )?;
    for f in file_names {
        if stmt.exists(rusqlite::params![f, device])? {
            out.insert(f.clone());
        }
    }
    Ok(out)
}

/// 托盘里的通知标题（跟托盘的语言）。
pub fn tray_title(strings: &crate::tray_i18n::TrayStrings) -> &'static str {
    let chinese = ["zh", "zh-TW"].into_iter().any(|locale| {
        crate::tray_i18n::get_tray_translations(Some(locale.to_string())).transcription_failed_title
            == strings.transcription_failed_title
    });
    if chinese {
        "同步已暂停"
    } else {
        "Sync Paused"
    }
}

// ---------------------------------------------------------------------------
// 应用这边的 Host
// ---------------------------------------------------------------------------

struct AppHost {
    app: AppHandle,
}

impl Host for AppHost {
    fn load_settings(&self) -> SyncSettings {
        super::settings_store(&self.app)
            .ok()
            .and_then(|s| s.get(STORE_KEY))
            .and_then(|v| serde_json::from_value(v).ok())
            .unwrap_or_default()
    }

    fn save_settings(&self, settings: &SyncSettings) {
        let Ok(store) = super::settings_store(&self.app) else {
            return;
        };
        match serde_json::to_value(settings) {
            Ok(v) => {
                store.set(STORE_KEY, v);
                if let Err(e) = store.save() {
                    log::warn!("Sync: failed to save the sync settings: {e}");
                }
            }
            Err(e) => log::warn!("Sync: failed to serialize the sync settings: {e}"),
        }
    }

    fn docs(&self) -> Option<Box<dyn spext_sync::docs::DocProvider>> {
        Some(Box::new(docs::AppDocs(AppModes {
            app: self.app.clone(),
        })))
    }

    fn applied(&self, changed: &BTreeSet<String>) {
        let has = |names: &[&str]| changed.iter().any(|c| names.contains(&c.as_str()));
        if has(&["term", "term_usage", "pair", "pair_count", "pair_example"]) {
            super::lexicon::reload();
        }
        if has(&["entry", "entry_edit"]) {
            // 新来的历史也统计进词库（和每次听写后一样），联想的检索从头建
            super::lexicon::after_sync();
        }
        if has(&["entry", "entry_edit", "accepted"]) {
            super::autocomplete::reindex();
        }
        if has(&["mode", "prompt"]) {
            super::modes::after_sync(&self.app);
        }
        let list: Vec<&String> = changed.iter().collect();
        if let Err(e) = self.app.emit(CHANGED_EVENT, list) {
            log::debug!("Sync: emitting {CHANGED_EVENT} failed: {e}");
        }
    }

    fn status(&self, view: &SyncView) {
        if let Ok(mut d) = DEVICE.lock() {
            d.clone_from(&view.device_id);
        }
        if let Err(e) = self.app.emit(STATUS_EVENT, view) {
            log::debug!("Sync: emitting {STATUS_EVENT} failed: {e}");
        }
    }

    fn alert(&self, stopped: Option<&str>) {
        match stopped {
            Some(code) => notices::raise(
                &self.app,
                Notice::new(NoticeCode::SyncStopped, NoticeSource::Sync)
                    .with_detail(code.to_string()),
            ),
            None => notices::clear(&self.app, NoticeSource::Sync),
        }
    }
}

/// 模式和提示词在应用里的读写。
struct AppModes {
    app: AppHandle,
}

impl docs::AppData for AppModes {
    fn modes(&self) -> Result<Vec<super::modes::Mode>, String> {
        Ok(super::modes::load(&self.app))
    }

    fn set_modes(&mut self, modes: Vec<super::modes::Mode>) -> Result<(), String> {
        super::modes::replace_from_sync(&self.app, modes);
        Ok(())
    }

    fn prompts(&self) -> Result<Vec<crate::settings::LLMPrompt>, String> {
        Ok(crate::settings::get_settings(&self.app).post_process_prompts)
    }

    fn set_prompts(&mut self, prompts: Vec<crate::settings::LLMPrompt>) -> Result<(), String> {
        let mut settings = crate::settings::get_settings(&self.app);
        // 选中的那套被别的设备删了：改选第一套
        if let Some(sel) = settings.post_process_selected_prompt_id.as_deref() {
            if !prompts.iter().any(|p| p.id == sel) {
                settings.post_process_selected_prompt_id = prompts.first().map(|p| p.id.clone());
            }
        }
        settings.post_process_prompts = prompts;
        crate::settings::write_settings(&self.app, settings);
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// 给设置页的命令
// ---------------------------------------------------------------------------

async fn call(req: Request) -> CallResult {
    let Some(h) = handle().cloned() else {
        return Err(SyncErrorView {
            code: "not_running".into(),
            transient: false,
            detail: None,
        });
    };
    tauri::async_runtime::spawn_blocking(move || h.call(req))
        .await
        .unwrap_or_else(|e| {
            Err(SyncErrorView {
                code: "not_running".into(),
                transient: false,
                detail: Some(e.to_string()),
            })
        })
}

fn unexpected() -> SyncErrorView {
    SyncErrorView {
        code: "unexpected".into(),
        transient: false,
        detail: None,
    }
}

fn view_of(r: CallResult) -> Result<SyncView, SyncErrorView> {
    match r? {
        Reply::View(v) => Ok(v),
        _ => Err(unexpected()),
    }
}

#[tauri::command]
#[specta::specta]
pub fn sync_get_state() -> SyncView {
    handle().map(|h| h.view()).unwrap_or_default()
}

#[tauri::command]
#[specta::specta]
pub fn sync_default_device_name() -> String {
    service::default_device_name()
}

#[tauri::command]
#[specta::specta]
pub async fn sync_start(
    server: String,
    invite: Option<String>,
    device_name: String,
) -> Result<SyncView, SyncErrorView> {
    view_of(
        call(Request::Start {
            server,
            invite,
            device_name,
        })
        .await,
    )
}

#[tauri::command]
#[specta::specta]
pub async fn sync_preview_join(
    text: String,
    server: Option<String>,
    device_name: String,
) -> Result<JoinPreviewView, SyncErrorView> {
    match call(Request::PreviewJoin {
        text,
        server,
        device_name,
    })
    .await?
    {
        Reply::Preview(p) => Ok(p),
        _ => Err(unexpected()),
    }
}

#[tauri::command]
#[specta::specta]
pub async fn sync_confirm_join(upload_existing: bool) -> Result<SyncView, SyncErrorView> {
    view_of(call(Request::ConfirmJoin { upload_existing }).await)
}

#[tauri::command]
#[specta::specta]
pub async fn sync_cancel_join() -> Result<SyncView, SyncErrorView> {
    view_of(call(Request::CancelJoin).await)
}

#[tauri::command]
#[specta::specta]
pub async fn sync_now() -> Result<SyncView, SyncErrorView> {
    view_of(call(Request::SyncNow).await)
}

#[tauri::command]
#[specta::specta]
pub async fn sync_upload_existing() -> Result<SyncView, SyncErrorView> {
    view_of(call(Request::UploadExisting).await)
}

#[tauri::command]
#[specta::specta]
pub async fn sync_pairing() -> Result<PairingView, SyncErrorView> {
    match call(Request::Pairing).await? {
        Reply::Pairing(p) => Ok(p),
        _ => Err(unexpected()),
    }
}

#[tauri::command]
#[specta::specta]
pub async fn sync_devices() -> Result<Vec<DeviceItem>, SyncErrorView> {
    match call(Request::Devices).await? {
        Reply::Devices(d) => Ok(d),
        _ => Err(unexpected()),
    }
}

#[tauri::command]
#[specta::specta]
pub async fn sync_revoke(id: String) -> Result<SyncView, SyncErrorView> {
    view_of(call(Request::Revoke { id }).await)
}

#[tauri::command]
#[specta::specta]
pub async fn sync_lost_device(id: Option<String>) -> Result<RotationView, SyncErrorView> {
    match call(Request::LostDevice { id }).await? {
        Reply::Rotation(r) => Ok(r),
        _ => Err(unexpected()),
    }
}

#[tauri::command]
#[specta::specta]
pub async fn sync_stop(wipe_server: bool) -> Result<SyncView, SyncErrorView> {
    view_of(call(Request::Stop { wipe_server }).await)
}

#[tauri::command]
#[specta::specta]
pub async fn sync_set_allow_insecure(allow: bool) -> Result<SyncView, SyncErrorView> {
    view_of(call(Request::SetAllowInsecure(allow)).await)
}

#[tauri::command]
#[specta::specta]
pub async fn sync_retry_key() -> Result<SyncView, SyncErrorView> {
    view_of(call(Request::RetryKey).await)
}

#[tauri::command]
#[specta::specta]
pub async fn sync_restore_key(code: String) -> Result<SyncView, SyncErrorView> {
    view_of(call(Request::RestoreKey { code }).await)
}

#[tauri::command]
#[specta::specta]
pub async fn sync_diagnostics() -> Result<DiagnosticsView, SyncErrorView> {
    match call(Request::Diagnostics).await? {
        Reply::Diagnostics(d) => Ok(d),
        _ => Err(unexpected()),
    }
}
