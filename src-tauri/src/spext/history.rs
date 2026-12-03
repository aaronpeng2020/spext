//! 历史记录里记下每条是用哪个模式输入的。
//!
//! Handy 的历史表由它自己的迁移序列（`managers/history.rs` 的 `MIGRATIONS`，按 SQLite 的
//! `user_version` 计数）管理。往里加列会和上游以后加的迁移撞号：用户库的版本号对上了，上游的
//! 迁移却会被跳过。所以在同一个 history.db 里另建一张表，`CREATE TABLE IF NOT EXISTS`，
//! 按录音文件名（Handy 每条历史唯一的 `file_name`）关联，不碰 Handy 的表和版本号。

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

fn open_at(db_path: &Path) -> rusqlite::Result<Connection> {
    let conn = Connection::open(db_path)?;
    conn.busy_timeout(std::time::Duration::from_secs(2))?;
    conn.execute(TABLE_SQL, [])?;
    Ok(conn)
}

fn open(app: &AppHandle) -> Option<Connection> {
    let db_path = crate::portable::app_data_dir(app).ok()?.join("history.db");
    open_at(&db_path)
        .map_err(|e| warn!("Failed to open the history database for modes: {e}"))
        .ok()
}

fn record_in(conn: &Connection, file_name: &str, mode: &ModeRef) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT OR REPLACE INTO spext_entry_modes (file_name, mode_id, mode_name) VALUES (?1, ?2, ?3)",
        params![file_name, mode.id, mode.name],
    )?;
    Ok(())
}

fn mode_in(conn: &Connection, file_name: &str) -> rusqlite::Result<Option<ModeRef>> {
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

/// 保存历史之前调用：这条录音是哪个模式。不属于模式的输入（命令行触发的 Handy 动作）不记。
pub fn record(app: &AppHandle, file_name: &str, mode: Option<&ModeRef>) {
    let Some(mode) = mode else {
        return;
    };
    if let Some(conn) = open(app) {
        if let Err(e) = record_in(&conn, file_name, mode) {
            warn!("Failed to record the mode of a history entry: {e}");
        }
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
        let version: i64 = conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(version, 4);
        drop(conn);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
