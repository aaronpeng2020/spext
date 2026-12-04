//! 应用在同步引擎之外要调的几个点（工作包 2 接）：都在应用自己的连接上调，同步没开时什么都不做。

use crate::local::history::{HistoryAdapter, ENTRY};
use crate::local::lexicon::{LexiconAdapter, ACCEPTED};
use crate::local::{self, mark_tomb, Result};
use rusqlite::{Connection, OptionalExtension};

fn installed(conn: &Connection) -> Result<bool> {
    conn.query_row(
        "SELECT COUNT(*) > 0 FROM sqlite_master WHERE type = 'table' AND name = 'spext_sync_ctl'",
        [],
        |r| r.get(0),
    )
}

/// 建 history.db 里的同步表和触发器（应用启动时调一次，之后 Handy 写的行就会被记下）。
pub fn install_history(conn: &Connection) -> Result<()> {
    local::install(conn, &HistoryAdapter)
}

/// 建 spext.db 里的同步表和触发器。
pub fn install_lexicon(conn: &Connection) -> Result<()> {
    local::install(conn, &LexiconAdapter)
}

/// 停止同步：删掉这个库里的同步触发器（之后本机写库不再记任何东西），见 [`crate::local::uninstall`]。
/// 库里没有同步表时什么都不做。[`crate::Engine::leave`] 已经会调，应用打开过引擎又没加入（预览后取消）时自己调。
pub fn uninstall(conn: &Connection) -> Result<()> {
    local::uninstall(conn)
}

/// 用户在历史面板里删了一条（不是按保留期清理）：到处都删。删行之前或之后调都行。
pub fn entry_deleted(conn: &Connection, file_name: &str) -> Result<()> {
    if !installed(conn)? {
        return Ok(());
    }
    // 行已经删掉时映射挪到了 retired（取最近的一个）
    let id: Option<String> = conn
        .query_row(
            "SELECT id FROM spext_sync_entry_ids WHERE file_name = ?1
             UNION ALL SELECT * FROM (SELECT id FROM spext_sync_entry_retired WHERE file_name = ?1 ORDER BY rowid DESC LIMIT 1)
             LIMIT 1",
            [file_name],
            |r| r.get(0),
        )
        .optional()?;
    match id {
        Some(id) => mark_tomb(conn, ENTRY, &id),
        None => Ok(()),
    }
}

/// 用户点了「清除被接受的联想」，并且要在所有设备上清除：给已经同步过的都打删除标记。
pub fn accepted_cleared(conn: &Connection) -> Result<()> {
    if !installed(conn)? {
        return Ok(());
    }
    let keys: Vec<String> = conn
        .prepare("SELECT key FROM spext_sync_rows WHERE coll = ?1 AND deleted = 0")?
        .query_map([ACCEPTED], |r| r.get(0))?
        .collect::<Result<Vec<_>>>()?;
    for k in keys {
        mark_tomb(conn, ACCEPTED, &k)?;
    }
    Ok(())
}
