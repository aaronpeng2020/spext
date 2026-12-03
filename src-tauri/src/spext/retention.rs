//! 历史长期保留、录音按期限清理（M2 工作包 2，设计见 docs/m2.md「历史长期保留」）。
//!
//! Handy 的保留设置（`recording_retention_period` + `history_limit`）删的是整条记录连同录音，默认只留
//! 最近 5 条。SPEXT 要靠历史积累词库、学习改正，所以：
//!
//! - **文字**：全新安装把 Handy 的保留设置设成「从不删除」（[`apply_new_install_default`]）；升级的用户如果
//!   设置还是 Handy 的默认值（保留最新 5 条），第一次启动时改一次（[`init`]，只做一次，改过的不动）。
//! - **录音**：SPEXT 自己的「录音文件保留」，默认 7 天。到期只删 WAV 文件，历史记录留着；加了星标的、
//!   转写的外部文件不删。设置存在 Handy 设置文件的独立键 `spext_history` 下。

use crate::settings::{AppSettings, RecordingRetentionPeriod};
use log::{info, warn};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use specta::Type;
use std::path::Path;
use std::sync::atomic::{AtomicI64, Ordering};
use tauri::AppHandle;

const STORE_KEY: &str = "spext_history";

/// 默认保留录音几天。7 天够回听、换模型重新转写最近说错的话；每天 100 条约 110 MB（docs/m2.md）。
pub const DEFAULT_AUDIO_DAYS: u32 = 7;
/// 可选的天数（0 = 永久保留）。
pub const AUDIO_DAY_CHOICES: [u32; 4] = [1, 7, 30, 0];

/// 保存历史之后最多隔多久清理一次（秒）。
const CLEANUP_EVERY_SECS: i64 = 600;

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Type)]
#[serde(default)]
pub struct HistoryRetention {
    /// 录音文件保留几天，0 = 永久
    pub audio_days: u32,
    /// 已经把 Handy 默认的「保留最新 5 条」改成长期保留了（只改一次）
    pub migrated: bool,
}

impl Default for HistoryRetention {
    fn default() -> Self {
        Self {
            audio_days: DEFAULT_AUDIO_DAYS,
            migrated: false,
        }
    }
}

fn load(app: &AppHandle) -> HistoryRetention {
    super::settings_store(app)
        .ok()
        .and_then(|s| s.get(STORE_KEY))
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default()
}

fn save(app: &AppHandle, r: &HistoryRetention) -> Result<(), String> {
    let store = super::settings_store(app)?;
    store.set(
        STORE_KEY,
        serde_json::to_value(r).map_err(|e| e.to_string())?,
    );
    Ok(())
}

/// 全新安装：文字历史不删（`spext::apply_new_install_defaults` 调用）。
pub fn apply_new_install_default(settings: &mut AppSettings) {
    settings.recording_retention_period = RecordingRetentionPeriod::Never;
}

/// 升级的用户：设置还是 Handy 的默认值（保留最新 5 条）时改成长期保留。改过的不动。
fn migrate(settings: &mut AppSettings) -> bool {
    if settings.recording_retention_period == RecordingRetentionPeriod::PreserveLimit
        && settings.history_limit == 5
    {
        settings.recording_retention_period = RecordingRetentionPeriod::Never;
        return true;
    }
    false
}

/// 启动时调用（`lib.rs` 的 `initialize_core_logic`）：只做一次的默认值迁移，然后在后台清理一次过期录音。
pub fn init(app: &AppHandle) {
    let mut r = load(app);
    if !r.migrated {
        let mut settings = crate::settings::get_settings(app);
        if migrate(&mut settings) {
            info!("History retention: keeping text history (was Handy's default of 5 entries)");
            crate::settings::write_settings(app, settings);
        }
        r.migrated = true;
        if let Err(e) = save(app, &r) {
            warn!("History retention: {e}");
        }
    }
    spawn_cleanup(app);
}

static LAST_CLEANUP: AtomicI64 = AtomicI64::new(0);
/// 已经清理到哪个时间点（秒），下次只看更晚的录音；改了期限后从头来。
static CLEANED_UNTIL: AtomicI64 = AtomicI64::new(0);

/// 保存一条历史后调用（`spext::history::record`）：隔一阵清理一次。
pub fn after_save(app: &AppHandle) {
    let now = chrono::Utc::now().timestamp();
    let last = LAST_CLEANUP.load(Ordering::SeqCst);
    if now - last < CLEANUP_EVERY_SECS {
        return;
    }
    spawn_cleanup(app);
}

fn spawn_cleanup(app: &AppHandle) {
    LAST_CLEANUP.store(chrono::Utc::now().timestamp(), Ordering::SeqCst);
    let app = app.clone();
    std::thread::spawn(move || {
        let days = load(&app).audio_days;
        let Ok(dir) = crate::portable::app_data_dir(&app) else {
            return;
        };
        let Some(conn) = super::history::open(&app) else {
            return;
        };
        match cleanup(
            &conn,
            &dir.join("recordings"),
            days,
            chrono::Utc::now().timestamp(),
        ) {
            Ok(n) if n > 0 => info!("Deleted {n} recording(s) older than {days} days"),
            Ok(_) => {}
            Err(e) => warn!("Recording cleanup failed: {e}"),
        }
    });
}

/// 删掉 `days` 天前的录音文件（不删历史记录；星标的、转写的外部文件不删），顺手清掉 SPEXT 表里
/// Handy 已经删掉的历史。返回删了几个文件。
pub(crate) fn cleanup(
    conn: &Connection,
    recordings: &Path,
    days: u32,
    now: i64,
) -> rusqlite::Result<usize> {
    if let Err(e) = super::entries::prune_orphans(conn) {
        warn!("Pruning SPEXT history rows: {e}");
    }
    if days == 0 {
        return Ok(0);
    }
    let cutoff = now - i64::from(days) * 86_400;
    let from = CLEANED_UNTIL.load(Ordering::SeqCst);
    let mut stmt = conn.prepare(
        "SELECT file_name FROM transcription_history
         WHERE saved = 0 AND source_name IS NULL AND timestamp >= ?1 AND timestamp < ?2",
    )?;
    let files = stmt
        .query_map(params![from, cutoff], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut n = 0;
    for f in files {
        // 文件名来自数据库，只接受不带路径的
        if f.contains(['/', '\\']) || f.contains("..") {
            continue;
        }
        let path = recordings.join(&f);
        if path.exists() {
            match std::fs::remove_file(&path) {
                Ok(()) => n += 1,
                Err(e) => warn!("Failed to delete an old recording: {e}"),
            }
        }
    }
    CLEANED_UNTIL.store(cutoff, Ordering::SeqCst);
    Ok(n)
}

#[tauri::command]
#[specta::specta]
pub fn get_history_retention(app: AppHandle) -> HistoryRetention {
    load(&app)
}

/// 改录音的保留天数（0 = 永久），马上按新期限清理一次。
#[tauri::command]
#[specta::specta]
pub fn set_audio_retention_days(app: AppHandle, days: u32) -> Result<HistoryRetention, String> {
    if !AUDIO_DAY_CHOICES.contains(&days) {
        return Err("invalid".into());
    }
    let mut r = load(&app);
    r.audio_days = days;
    save(&app, &r)?;
    CLEANED_UNTIL.store(0, Ordering::SeqCst);
    spawn_cleanup(&app);
    Ok(r)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spext::entries::tests::{insert, test_db};

    #[test]
    fn only_handys_default_is_migrated() {
        let mut s = crate::settings::get_default_settings();
        assert_eq!(
            s.recording_retention_period,
            RecordingRetentionPeriod::PreserveLimit
        );
        assert!(migrate(&mut s));
        assert_eq!(
            s.recording_retention_period,
            RecordingRetentionPeriod::Never
        );
        let mut s = crate::settings::get_default_settings();
        s.history_limit = 50;
        assert!(!migrate(&mut s));
        let mut s = crate::settings::get_default_settings();
        s.recording_retention_period = RecordingRetentionPeriod::Weeks2;
        assert!(!migrate(&mut s));
        let mut s = crate::settings::get_default_settings();
        apply_new_install_default(&mut s);
        assert_eq!(
            s.recording_retention_period,
            RecordingRetentionPeriod::Never
        );
    }

    #[test]
    fn old_recordings_go_but_entries_stay() {
        let (dir, conn) = test_db();
        let rec = dir.join("recordings");
        let day = 86_400;
        let now = 100 * day;
        let old = insert(&conn, now - 10 * day, "很早的一句", None);
        let starred = insert(&conn, now - 10 * day + 1, "加了星标", None);
        conn.execute(
            "UPDATE transcription_history SET saved = 1 WHERE file_name = ?1",
            [&starred],
        )
        .unwrap();
        let recent = insert(&conn, now - day, "昨天的一句", None);
        for f in [&old, &starred, &recent] {
            std::fs::write(rec.join(f), b"RIFF").unwrap();
        }
        CLEANED_UNTIL.store(0, Ordering::SeqCst);
        assert_eq!(cleanup(&conn, &rec, 7, now).unwrap(), 1);
        assert!(!rec.join(&old).exists());
        assert!(rec.join(&starred).exists() && rec.join(&recent).exists());
        let rows: i64 = conn
            .query_row("SELECT COUNT(*) FROM transcription_history", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(rows, 3);
        // 永久保留：不删
        CLEANED_UNTIL.store(0, Ordering::SeqCst);
        assert_eq!(cleanup(&conn, &rec, 0, now + 30 * day).unwrap(), 0);
        assert!(rec.join(&recent).exists());
        drop(conn);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
