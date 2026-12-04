//! 历史记录里记下每条是用哪个模式输入的、校正得怎样（工作包 4：用了 LLM 的输出、LLM 没改、
//! 还是退回了规则层结果以及原因）、本地还是线上识别的（工作包 6）。
//!
//! Handy 的历史表由它自己的迁移序列（`managers/history.rs` 的 `MIGRATIONS`，按 SQLite 的
//! `user_version` 计数）管理。往里加列会和上游以后加的迁移撞号：用户库的版本号对上了，上游的
//! 迁移却会被跳过。所以在同一个 history.db 里另建一张表，`CREATE TABLE IF NOT EXISTS`，
//! 按录音文件名（Handy 每条历史唯一的 `file_name`）关联，不碰 Handy 的表和版本号。

use super::asr::AsrRecord;
use super::correction::CorrectionRecord;
use super::modes::{self, ModeRef};
use log::warn;
use rusqlite::{params, Connection, OptionalExtension};
use std::path::Path;
use tauri::AppHandle;

const TABLE_SQL: &str = "CREATE TABLE IF NOT EXISTS spext_entry_modes (
    file_name TEXT PRIMARY KEY,
    mode_id TEXT NOT NULL,
    mode_name TEXT NOT NULL
)";

const CORRECTIONS_SQL: &str = "CREATE TABLE IF NOT EXISTS spext_entry_corrections (
    file_name TEXT PRIMARY KEY,
    status TEXT NOT NULL,
    reason TEXT,
    latency_ms INTEGER
)";

const ASR_SQL: &str = "CREATE TABLE IF NOT EXISTS spext_entry_asr (
    file_name TEXT PRIMARY KEY,
    engine TEXT NOT NULL,
    provider TEXT,
    model TEXT,
    error TEXT,
    latency_ms INTEGER
)";

pub(super) fn open_at(db_path: &Path) -> rusqlite::Result<Connection> {
    let conn = Connection::open(db_path)?;
    conn.busy_timeout(std::time::Duration::from_secs(2))?;
    conn.execute(TABLE_SQL, [])?;
    conn.execute(CORRECTIONS_SQL, [])?;
    conn.execute(ASR_SQL, [])?;
    conn.execute(super::entries::EDITS_SQL, [])?;
    conn.execute(super::translate::TABLE_SQL, [])?;
    Ok(conn)
}

pub(super) fn open(app: &AppHandle) -> Option<Connection> {
    let db_path = crate::portable::app_data_dir(app).ok()?.join("history.db");
    open_at(&db_path)
        .map_err(|e| warn!("Failed to open the history database for modes: {e}"))
        .ok()
}

pub(super) fn record_in(
    conn: &Connection,
    file_name: &str,
    mode: &ModeRef,
) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT OR REPLACE INTO spext_entry_modes (file_name, mode_id, mode_name) VALUES (?1, ?2, ?3)",
        params![file_name, mode.id, mode.name],
    )?;
    Ok(())
}

pub(super) fn mode_in(conn: &Connection, file_name: &str) -> rusqlite::Result<Option<ModeRef>> {
    conn.query_row(
        "SELECT mode_id, mode_name FROM spext_entry_modes WHERE file_name = ?1",
        params![file_name],
        |row| {
            Ok(ModeRef {
                id: row.get(0)?,
                name: row.get(1)?,
            })
        },
    )
    .optional()
}

fn record_correction_in(
    conn: &Connection,
    file_name: &str,
    correction: Option<&CorrectionRecord>,
) -> rusqlite::Result<()> {
    match correction {
        Some(c) => conn.execute(
            "INSERT OR REPLACE INTO spext_entry_corrections (file_name, status, reason, latency_ms) VALUES (?1, ?2, ?3, ?4)",
            params![file_name, c.status, c.reason, c.latency_ms.map(|v| v as i64)],
        )?,
        None => conn.execute(
            "DELETE FROM spext_entry_corrections WHERE file_name = ?1",
            params![file_name],
        )?,
    };
    Ok(())
}

fn correction_in(conn: &Connection, file_name: &str) -> rusqlite::Result<Option<CorrectionRecord>> {
    conn.query_row(
        "SELECT status, reason, latency_ms FROM spext_entry_corrections WHERE file_name = ?1",
        params![file_name],
        |row| {
            Ok(CorrectionRecord {
                status: row.get(0)?,
                reason: row.get(1)?,
                latency_ms: row.get::<_, Option<i64>>(2)?.map(|v| v.max(0) as u64),
                translation: None,
            })
        },
    )
    .optional()
}

fn record_asr_in(conn: &Connection, file_name: &str, r: &AsrRecord) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT OR REPLACE INTO spext_entry_asr (file_name, engine, provider, model, error, latency_ms) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            file_name,
            r.engine,
            r.provider,
            r.model,
            r.error,
            r.latency_ms.map(|v| v as i64)
        ],
    )?;
    Ok(())
}

fn asr_in(conn: &Connection, file_name: &str) -> rusqlite::Result<Option<AsrRecord>> {
    conn.query_row(
        "SELECT engine, provider, model, error, latency_ms FROM spext_entry_asr WHERE file_name = ?1",
        params![file_name],
        |row| {
            Ok(AsrRecord {
                engine: row.get(0)?,
                provider: row.get(1)?,
                model: row.get(2)?,
                error: row.get(3)?,
                latency_ms: row.get::<_, Option<i64>>(4)?.map(|v| v.max(0) as u64),
            })
        },
    )
    .optional()
}

/// 识别完（成功、退回本地或失败）调用：这条录音是本地还是线上识别的、用的哪个服务。
pub fn record_asr(app: &AppHandle, file_name: &str, record: &AsrRecord) {
    if let Some(conn) = open(app) {
        if let Err(e) = record_asr_in(&conn, file_name, record) {
            warn!("Failed to record the recognizer of a history entry: {e}");
        }
    }
}

/// 这条录音是哪个模式输入的（模式 id）。
pub fn mode_of(app: &AppHandle, file_name: &str) -> Option<String> {
    let conn = open(app)?;
    mode_in(&conn, file_name).ok()?.map(|m| m.id)
}

/// 保存历史之前调用：这条录音是哪个模式、校正得怎样。不属于模式的输入（命令行触发的 Handy 动作）
/// 不记模式；没走 SPEXT 校正的不记校正。
pub fn record(
    app: &AppHandle,
    file_name: &str,
    mode: Option<&ModeRef>,
    correction: Option<&CorrectionRecord>,
) {
    // 个人词库：这条存进历史后在后台统计
    super::lexicon::after_dictation();
    // 「修正上一句」：记下这条的录音文件名，粘贴成功后和粘贴的文本对上
    super::fix::note_entry(file_name);
    // 到期的录音文件（文字历史长期保留，录音按期限清理）
    super::retention::after_save(app);
    if mode.is_none() && correction.is_none() {
        return;
    }
    let Some(conn) = open(app) else {
        return;
    };
    if let Some(mode) = mode {
        if let Err(e) = record_in(&conn, file_name, mode) {
            warn!("Failed to record the mode of a history entry: {e}");
        }
    }
    write_correction(&conn, file_name, correction);
}

/// 校正和翻译（M4）各记各的表：只翻译了的不记校正，见 `translate::correction_row`。
fn write_correction(conn: &Connection, file_name: &str, correction: Option<&CorrectionRecord>) {
    let row = super::translate::correction_row(correction);
    if let Err(e) = record_correction_in(conn, file_name, row) {
        warn!("Failed to record the correction of a history entry: {e}");
    }
    let translation = correction.and_then(|c| c.translation.as_ref());
    if let Err(e) = super::translate::record_in(conn, file_name, translation) {
        warn!("Failed to record the translation of a history entry: {e}");
    }
}

/// 在历史里重新转写后调用：换成这次的校正结果（这次没走 SPEXT 校正就删掉旧的）。
pub fn record_correction(app: &AppHandle, file_name: &str, correction: Option<&CorrectionRecord>) {
    if let Some(conn) = open(app) {
        write_correction(&conn, file_name, correction);
    }
}

/// 在历史里「重新转写」时用那个模式现在的提示词（模式已删或没设提示词时不覆盖）。
pub fn prompt_for(app: &AppHandle, file_name: &str) -> Option<String> {
    let conn = open(app)?;
    let recorded = mode_in(&conn, file_name).ok()??;
    modes::load(app)
        .into_iter()
        .find(|m| m.id == recorded.id)
        .and_then(|m| m.prompt_id)
}

/// 历史列表里每条显示的模式名（记录时的名字）。
#[tauri::command]
#[specta::specta]
pub fn get_history_mode(app: AppHandle, file_name: String) -> Option<ModeRef> {
    let conn = open(&app)?;
    mode_in(&conn, &file_name)
        .map_err(|e| warn!("Failed to read the mode of a history entry: {e}"))
        .ok()
        .flatten()
}

/// 历史列表里每条显示的校正状态。
#[tauri::command]
#[specta::specta]
pub fn get_history_correction(app: AppHandle, file_name: String) -> Option<CorrectionRecord> {
    let conn = open(&app)?;
    correction_in(&conn, &file_name)
        .map_err(|e| warn!("Failed to read the correction of a history entry: {e}"))
        .ok()
        .flatten()
}

/// 历史列表里每条显示的识别方式（本地 / 线上服务商、线上失败的原因）。
#[tauri::command]
#[specta::specta]
pub fn get_history_asr(app: AppHandle, file_name: String) -> Option<AsrRecord> {
    let conn = open(&app)?;
    asr_in(&conn, &file_name)
        .map_err(|e| warn!("Failed to read the recognizer of a history entry: {e}"))
        .ok()
        .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_and_reads_back_modes_next_to_handy_tables() {
        let dir = std::env::temp_dir().join(format!("spext-history-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join("history.db");
        // Handy 自己的表和版本号不受影响
        {
            let conn = Connection::open(&db).unwrap();
            conn.execute_batch(
                "CREATE TABLE transcription_history (id INTEGER PRIMARY KEY, file_name TEXT);
                 PRAGMA user_version = 4;",
            )
            .unwrap();
        }
        let conn = open_at(&db).unwrap();
        let mode = ModeRef {
            id: "transcribe".into(),
            name: "听写".into(),
        };
        record_in(&conn, "handy-1.wav", &mode).unwrap();
        assert_eq!(mode_in(&conn, "handy-1.wav").unwrap(), Some(mode));
        assert_eq!(mode_in(&conn, "handy-2.wav").unwrap(), None);
        // 同一条再记一次（重新录同名文件）以新的为准
        let renamed = ModeRef {
            id: "transcribe".into(),
            name: "原样".into(),
        };
        record_in(&conn, "handy-1.wav", &renamed).unwrap();
        assert_eq!(mode_in(&conn, "handy-1.wav").unwrap(), Some(renamed));
        // 校正记录：记下、覆盖、删掉
        let fell_back = CorrectionRecord {
            status: "fallback".into(),
            reason: Some("timeout".into()),
            latency_ms: Some(1500),
            translation: None,
        };
        record_correction_in(&conn, "handy-1.wav", Some(&fell_back)).unwrap();
        assert_eq!(
            correction_in(&conn, "handy-1.wav").unwrap(),
            Some(fell_back)
        );
        let corrected = CorrectionRecord {
            status: "corrected".into(),
            reason: None,
            latency_ms: Some(420),
            translation: None,
        };
        record_correction_in(&conn, "handy-1.wav", Some(&corrected)).unwrap();
        assert_eq!(
            correction_in(&conn, "handy-1.wav").unwrap(),
            Some(corrected)
        );
        record_correction_in(&conn, "handy-1.wav", None).unwrap();
        assert_eq!(correction_in(&conn, "handy-1.wav").unwrap(), None);
        // 识别方式：线上失败退回本地，重试后改成线上成功
        let fell_back = AsrRecord {
            engine: "local".into(),
            provider: Some("Groq".into()),
            model: Some("qwen3-asr-1.7b".into()),
            error: Some("timeout".into()),
            latency_ms: Some(10_000),
        };
        assert_eq!(asr_in(&conn, "handy-1.wav").unwrap(), None);
        record_asr_in(&conn, "handy-1.wav", &fell_back).unwrap();
        assert_eq!(asr_in(&conn, "handy-1.wav").unwrap(), Some(fell_back));
        let online = AsrRecord {
            engine: "online".into(),
            provider: Some("Groq".into()),
            model: Some("whisper-large-v3-turbo".into()),
            error: None,
            latency_ms: Some(480),
        };
        record_asr_in(&conn, "handy-1.wav", &online).unwrap();
        assert_eq!(asr_in(&conn, "handy-1.wav").unwrap(), Some(online));

        let version: i64 = conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(version, 4);
        drop(conn);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
