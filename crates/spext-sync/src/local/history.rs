//! `history.db`：Handy 的 `transcription_history` 加 SPEXT 的 `spext_entry_*` 表。
//!
//! 集合：
//! - `entry`：一条历史（Handy 的行 + 模式、校正状态、识别引擎、翻译状态），主键是同步 id（UUIDv7）。
//! - `entry_edit`：用户改后的文本，主键同条目的同步 id。
//!
//! Handy 的表不改结构：同步 id 放在 `spext_sync_entry_ids(file_name, id)`，触发器在新行插入时分配。
//! 行被删掉（Handy 按条数 / 时间清理、SPEXT 的保留期）= 本机忘掉，不传播；用户删除要调
//! [`crate::hooks::entry_deleted`]。

use super::{
    mark_sql, uuid7_sql, ver_of_ms_sql, Adapter, Applied, ApplyEffects, Loaded, Result,
    WHEN_ACTIVE, WHEN_LOCAL,
};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Map, Value};

pub const ENTRY: &str = "entry";
pub const ENTRY_EDIT: &str = "entry_edit";

/// SPEXT 在 history.db 里的表（和 src-tauri/src/spext/history.rs、entries.rs、translate.rs 里的建表语句一致；
/// 应用一般已经建好了，这里 `IF NOT EXISTS` 只是保证触发器建得上）。
const SPEXT_TABLES: &str = "
CREATE TABLE IF NOT EXISTS spext_entry_modes (
    file_name TEXT PRIMARY KEY, mode_id TEXT NOT NULL, mode_name TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS spext_entry_corrections (
    file_name TEXT PRIMARY KEY, status TEXT NOT NULL, reason TEXT, latency_ms INTEGER);
CREATE TABLE IF NOT EXISTS spext_entry_asr (
    file_name TEXT PRIMARY KEY, engine TEXT NOT NULL, provider TEXT, model TEXT, error TEXT, latency_ms INTEGER);
CREATE TABLE IF NOT EXISTS spext_entry_edits (
    file_name TEXT PRIMARY KEY, id TEXT NOT NULL, edited_text TEXT NOT NULL, source TEXT NOT NULL,
    created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL, deleted INTEGER NOT NULL DEFAULT 0);
CREATE TABLE IF NOT EXISTS spext_entry_translations (
    file_name TEXT PRIMARY KEY, target TEXT NOT NULL, source_lang TEXT, status TEXT NOT NULL,
    reason TEXT, latency_ms INTEGER, corrected INTEGER NOT NULL DEFAULT 0);
CREATE TABLE IF NOT EXISTS spext_sync_entry_ids (
    file_name TEXT PRIMARY KEY,
    id TEXT NOT NULL UNIQUE
);
CREATE TABLE IF NOT EXISTS spext_sync_entry_retired (
    file_name TEXT NOT NULL,
    id TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS spext_sync_entry_retired_file ON spext_sync_entry_retired (file_name);
-- Handy 的历史表没有按 file_name 的索引；同步按 file_name 找行，没有它 5 万条时每条都要扫全表。
-- 只加索引，不动 Handy 的列和迁移版本。
CREATE INDEX IF NOT EXISTS spext_sync_th_file ON transcription_history (file_name);
";

/// 行删掉以后把映射挪走：以后同名的新行（同一秒录的、或删了又从别处同步回来）拿新的同步 id。
const RETIRE_SQL: &str = "INSERT INTO spext_sync_entry_retired (file_name, id)
       SELECT file_name, id FROM spext_sync_entry_ids WHERE file_name = {F};
     DELETE FROM spext_sync_entry_ids WHERE file_name = {F};";

/// 触发器的版本（见 [`crate::local::install`]）。改了 [`Adapter::triggers`] 就加一。
pub const TRIGGERS_VERSION: u32 = 1;

/// Handy 的列（同步哪些）。`id`（本机自增）不同步。
const HANDY_COLUMNS: &[&str] = &[
    "file_name",
    "timestamp",
    "saved",
    "title",
    "transcription_text",
    "post_processed_text",
    "post_process_prompt",
    "post_process_requested",
    "source_name",
    "language",
    "language_source",
];

/// 挂在条目上的 SPEXT 表：表名、记录里的字段名、列。
const SIDE_TABLES: &[(&str, &str, &[&str])] = &[
    ("spext_entry_modes", "mode", &["mode_id", "mode_name"]),
    (
        "spext_entry_corrections",
        "correction",
        &["status", "reason", "latency_ms"],
    ),
    (
        "spext_entry_asr",
        "asr",
        &["engine", "provider", "model", "error", "latency_ms"],
    ),
    (
        "spext_entry_translations",
        "translation",
        &[
            "target",
            "source_lang",
            "status",
            "reason",
            "latency_ms",
            "corrected",
        ],
    ),
];

pub struct HistoryAdapter;

fn ensure_id_sql(file_name_expr: &str) -> String {
    format!(
        "INSERT INTO spext_sync_entry_ids (file_name, id) SELECT {file_name_expr}, {}
         WHERE NOT EXISTS (SELECT 1 FROM spext_sync_entry_ids WHERE file_name = {file_name_expr});",
        uuid7_sql()
    )
}

fn id_of(file_name_expr: &str) -> String {
    format!("SELECT id AS k FROM spext_sync_entry_ids WHERE file_name = {file_name_expr}")
}

fn has_column(conn: &Connection, table: &str, col: &str) -> Result<bool> {
    conn.query_row(
        &format!("SELECT COUNT(*) > 0 FROM pragma_table_info('{table}') WHERE name = ?1"),
        [col],
        |r| r.get(0),
    )
}

fn sql_to_json(v: rusqlite::types::ValueRef<'_>) -> Value {
    use rusqlite::types::ValueRef::*;
    match v {
        Null => Value::Null,
        Integer(i) => json!(i),
        Real(f) => json!(f),
        Text(t) => json!(String::from_utf8_lossy(t)),
        Blob(_) => Value::Null,
    }
}

fn json_to_sql(v: Option<&Value>) -> rusqlite::types::Value {
    use rusqlite::types::Value as S;
    match v {
        None | Some(Value::Null) => S::Null,
        Some(Value::Bool(b)) => S::Integer(*b as i64),
        Some(Value::Number(n)) => n
            .as_i64()
            .map(S::Integer)
            .or_else(|| n.as_f64().map(S::Real))
            .unwrap_or(S::Null),
        Some(Value::String(s)) => S::Text(s.clone()),
        Some(other) => S::Text(other.to_string()),
    }
}

/// 条目的同步 id 必须是小写、带连字符的 UUID（`xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx`，协议 §6.4）。
/// 它会拼进本机生成的文件名里（`sync-<id>.wav`），所以不能放任意字符。
pub fn is_entry_id(id: &str) -> bool {
    id.len() == 36
        && id.bytes().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            _ => b.is_ascii_digit() || (b'a'..=b'f').contains(&b),
        })
}

/// 远端给的录音文件名能不能原样用（协议 §6.4）：应用会拿它在录音目录里拼路径、删文件，
/// 所以只收「一个文件名」：1～100 个 `A–Z a–z 0–9 . _ -`，不以 `.` 开头，没有 `..`，
/// 不是 Windows 的保留设备名（`CON`、`NUL`、`COM1`……）。不合格的用本机生成的名字。
pub fn is_safe_file_name(name: &str) -> bool {
    if name.is_empty()
        || name.len() > 100
        || name.starts_with('.')
        || name.contains("..")
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'_' || b == b'-')
    {
        return false;
    }
    let stem = name.split('.').next().unwrap_or("").to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ((stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.len() == 4
            && stem.as_bytes()[3].is_ascii_digit());
    !reserved
}

fn file_name_of(conn: &Connection, id: &str) -> Result<Option<String>> {
    conn.prepare_cached("SELECT file_name FROM spext_sync_entry_ids WHERE id = ?1")?
        .query_row([id], |r| r.get(0))
        .optional()
}

fn row_exists(conn: &Connection, file_name: &str) -> Result<bool> {
    conn.prepare_cached("SELECT COUNT(*) > 0 FROM transcription_history WHERE file_name = ?1")?
        .query_row([file_name], |r| r.get(0))
}

impl HistoryAdapter {
    fn load_entry(conn: &Connection, id: &str) -> Result<Loaded> {
        let Some(fname) = file_name_of(conn, id)? else {
            return Ok(Loaded::Forget);
        };
        let cols = HANDY_COLUMNS.join(", ");
        let row: Option<Map<String, Value>> = conn
            .prepare_cached(&format!(
                "SELECT {cols} FROM transcription_history WHERE file_name = ?1 ORDER BY id LIMIT 1"
            ))?
            .query_row([&fname], |r| {
                let mut m = Map::new();
                for (i, c) in HANDY_COLUMNS.iter().enumerate() {
                    let mut v = sql_to_json(r.get_ref(i)?);
                    if matches!(*c, "saved" | "post_process_requested") {
                        v = json!(v.as_i64().unwrap_or(0) != 0);
                    }
                    m.insert((*c).to_string(), v);
                }
                Ok(m)
            })
            .optional()?;
        let Some(mut m) = row else {
            return Ok(Loaded::Forget);
        };
        for (table, field, cols) in SIDE_TABLES {
            let sql = format!(
                "SELECT {} FROM {table} WHERE file_name = ?1",
                cols.join(", ")
            );
            let side: Option<Map<String, Value>> = conn
                .prepare_cached(&sql)?
                .query_row([&fname], |r| {
                    let mut s = Map::new();
                    for (i, c) in cols.iter().enumerate() {
                        s.insert((*c).to_string(), sql_to_json(r.get_ref(i)?));
                    }
                    Ok(s)
                })
                .optional()?;
            m.insert(
                (*field).to_string(),
                side.map(Value::Object).unwrap_or(Value::Null),
            );
        }
        Ok(Loaded::Live(Value::Object(m)))
    }

    fn load_edit(conn: &Connection, id: &str) -> Result<Loaded> {
        let Some(fname) = file_name_of(conn, id)? else {
            return Ok(Loaded::Forget);
        };
        let row = conn
            .prepare_cached(
                "SELECT edited_text, source, created_at, updated_at, deleted FROM spext_entry_edits WHERE file_name = ?1",
            )?
            .query_row([&fname], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, i64>(3)?,
                    r.get::<_, i64>(4)? != 0,
                ))
            })
            .optional()?;
        Ok(match row {
            None => Loaded::Forget,
            Some((text, source, created, updated, deleted)) => Loaded::Live(json!({
                "edited_text": text,
                "source": source,
                "created_at": created,
                "updated_at": updated,
                "deleted": deleted,
            })),
        })
    }

    fn apply_entry(
        conn: &Connection,
        id: &str,
        body: Option<&Value>,
        fx: &mut ApplyEffects,
    ) -> Result<Applied> {
        if !is_entry_id(id) {
            // 主键会拼进文件名；不是我们发的格式，不收
            return Ok(Applied::Reject);
        }
        let local = file_name_of(conn, id)?;
        let Some(body) = body else {
            // 删除：删掉行和 SPEXT 的附表，留着映射（以后同一个 id 的记录还能对上）
            if let Some(fname) = local {
                // 只把合法的文件名交给应用去删录音（本机生成的都合法；双保险）
                if row_exists(conn, &fname)? && is_safe_file_name(&fname) {
                    fx.removed_files.push(fname.clone());
                }
                conn.execute(
                    "DELETE FROM transcription_history WHERE file_name = ?1",
                    [&fname],
                )?;
                for (table, _, _) in SIDE_TABLES {
                    conn.execute(
                        &format!("DELETE FROM {table} WHERE file_name = ?1"),
                        [&fname],
                    )?;
                }
                conn.execute(
                    "UPDATE spext_entry_edits SET deleted = 1 WHERE file_name = ?1",
                    [&fname],
                )?;
                // 参数绑定，不拼字符串（文件名里可能有任何字符）
                conn.execute(
                    "INSERT INTO spext_sync_entry_retired (file_name, id)
                     SELECT file_name, id FROM spext_sync_entry_ids WHERE file_name = ?1",
                    [&fname],
                )?;
                conn.execute(
                    "DELETE FROM spext_sync_entry_ids WHERE file_name = ?1",
                    [&fname],
                )?;
            }
            return Ok(Applied::Done);
        };
        let Some(obj) = body.as_object() else {
            return Ok(Applied::Skip);
        };
        let fname = match local {
            Some(f) => f,
            None => {
                // 新条目：沿用原设备的文件名，本机已经有同名的（两台设备同一秒录的）或者名字不合法
                // （路径、`..`、奇怪的字符：应用删录音时会拿它拼路径）就用本机生成的
                let wanted = obj
                    .get("file_name")
                    .and_then(Value::as_str)
                    .filter(|s| is_safe_file_name(s))
                    .map(str::to_string);
                let taken = |f: &str| -> Result<bool> {
                    Ok(row_exists(conn, f)?
                        || conn.query_row(
                            "SELECT COUNT(*) > 0 FROM spext_sync_entry_ids WHERE file_name = ?1",
                            [f],
                            |r| r.get(0),
                        )?)
                };
                let f = match wanted {
                    Some(w) if !taken(&w)? => w,
                    _ => format!("sync-{id}.wav"),
                };
                conn.execute(
                    "INSERT INTO spext_sync_entry_ids (file_name, id) VALUES (?1, ?2)",
                    params![f, id],
                )?;
                conn.execute("DELETE FROM spext_sync_entry_retired WHERE id = ?1", [id])?;
                f
            }
        };
        let values: Vec<rusqlite::types::Value> = HANDY_COLUMNS
            .iter()
            .map(|c| match *c {
                "file_name" => rusqlite::types::Value::Text(fname.clone()),
                "title" | "transcription_text" => rusqlite::types::Value::Text(
                    obj.get(*c)
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string(),
                ),
                "timestamp" | "saved" | "post_process_requested" => {
                    match json_to_sql(obj.get(*c)) {
                        rusqlite::types::Value::Null => rusqlite::types::Value::Integer(0),
                        v => v,
                    }
                }
                _ => json_to_sql(obj.get(*c)),
            })
            .collect();
        if row_exists(conn, &fname)? {
            let sets: Vec<String> = HANDY_COLUMNS
                .iter()
                .enumerate()
                .skip(1)
                .map(|(i, c)| format!("{c} = ?{}", i + 1))
                .collect();
            conn.prepare_cached(&format!(
                "UPDATE transcription_history SET {} WHERE file_name = ?1",
                sets.join(", ")
            ))?
            .execute(rusqlite::params_from_iter(values.iter()))?;
        } else {
            let marks: Vec<String> = (1..=HANDY_COLUMNS.len()).map(|i| format!("?{i}")).collect();
            conn.prepare_cached(&format!(
                "INSERT INTO transcription_history ({}) VALUES ({})",
                HANDY_COLUMNS.join(", "),
                marks.join(", ")
            ))?
            .execute(rusqlite::params_from_iter(values.iter()))?;
        }
        for (table, field, cols) in SIDE_TABLES {
            match obj.get(*field).and_then(Value::as_object) {
                Some(side) => {
                    let mut vals = vec![rusqlite::types::Value::Text(fname.clone())];
                    vals.extend(cols.iter().map(|c| match json_to_sql(side.get(*c)) {
                        // 这几列 NOT NULL
                        rusqlite::types::Value::Null
                            if matches!(
                                *c,
                                "mode_id" | "mode_name" | "status" | "engine" | "target"
                            ) =>
                        {
                            rusqlite::types::Value::Text(String::new())
                        }
                        rusqlite::types::Value::Null if *c == "corrected" => {
                            rusqlite::types::Value::Integer(0)
                        }
                        v => v,
                    }));
                    let marks: Vec<String> =
                        (1..=cols.len() + 1).map(|i| format!("?{i}")).collect();
                    conn.prepare_cached(&format!(
                        "INSERT OR REPLACE INTO {table} (file_name, {}) VALUES ({})",
                        cols.join(", "),
                        marks.join(", ")
                    ))?
                    .execute(rusqlite::params_from_iter(vals.iter()))?;
                }
                None => {
                    conn.execute(
                        &format!("DELETE FROM {table} WHERE file_name = ?1"),
                        [&fname],
                    )?;
                }
            }
        }
        Ok(Applied::Done)
    }

    fn apply_edit(conn: &Connection, id: &str, body: Option<&Value>) -> Result<Applied> {
        if !is_entry_id(id) {
            return Ok(Applied::Reject);
        }
        let Some(fname) = file_name_of(conn, id)? else {
            // 条目还没到；条目已经删了（或本机忘掉了）就不用等
            return Ok(if body.is_some() && !super::parent_gone(conn, ENTRY, id)? {
                Applied::Defer
            } else {
                Applied::Skip
            });
        };
        if !row_exists(conn, &fname)? {
            // 条目在本机已经没了
            return Ok(Applied::Skip);
        }
        let Some(b) = body.and_then(Value::as_object) else {
            conn.execute(
                "UPDATE spext_entry_edits SET deleted = 1 WHERE file_name = ?1",
                [&fname],
            )?;
            return Ok(Applied::Done);
        };
        let text = b.get("edited_text").and_then(Value::as_str).unwrap_or("");
        let source = b.get("source").and_then(Value::as_str).unwrap_or("history");
        let created = b.get("created_at").and_then(Value::as_i64).unwrap_or(0);
        let updated = b
            .get("updated_at")
            .and_then(Value::as_i64)
            .unwrap_or(created);
        let deleted = b.get("deleted").and_then(Value::as_bool).unwrap_or(false);
        conn.execute(
            "INSERT INTO spext_entry_edits (file_name, id, edited_text, source, created_at, updated_at, deleted)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(file_name) DO UPDATE SET edited_text = excluded.edited_text, source = excluded.source,
                created_at = MIN(created_at, excluded.created_at), updated_at = excluded.updated_at,
                deleted = excluded.deleted",
            params![
                fname,
                uuid::Uuid::now_v7().to_string(),
                text,
                source,
                created,
                updated,
                deleted
            ],
        )?;
        Ok(Applied::Done)
    }
}

impl Adapter for HistoryAdapter {
    fn name(&self) -> &'static str {
        "history"
    }

    fn collections(&self) -> &'static [&'static str] {
        &[ENTRY, ENTRY_EDIT]
    }

    fn delete_wins(&self, coll: &str) -> bool {
        coll == ENTRY
    }

    fn install(&self, conn: &Connection) -> Result<()> {
        // Handy 的表由 Handy 建；这里只检查列齐不齐（应用先打开 HistoryManager 再开同步）
        for c in HANDY_COLUMNS {
            if !has_column(conn, "transcription_history", c)? {
                return Err(rusqlite::Error::InvalidColumnName(format!(
                    "transcription_history.{c} (open the history database with the app first)"
                )));
            }
        }
        conn.execute_batch(SPEXT_TABLES)
    }

    fn triggers_version(&self) -> u32 {
        TRIGGERS_VERSION
    }

    fn reconcile(&self, conn: &Connection) -> Result<()> {
        // 触发器不在时被删掉的历史行：照 `spext_sync_th_del` 做（记成本机忘掉、挪走同步 id）。
        // 用户的删除这时候也没有记删除标记（同步停着，`hooks::entry_deleted` 不记），只能当本机忘掉。
        conn.execute_batch(&format!(
            "UPDATE spext_sync_rows SET gone = 1 WHERE coll IN ('{ENTRY}', '{ENTRY_EDIT}') AND deleted = 0
               AND key IN (SELECT id FROM spext_sync_entry_ids
                           WHERE file_name NOT IN (SELECT file_name FROM transcription_history));
             INSERT INTO spext_sync_entry_retired (file_name, id)
               SELECT file_name, id FROM spext_sync_entry_ids
               WHERE file_name NOT IN (SELECT file_name FROM transcription_history);
             DELETE FROM spext_sync_entry_ids
               WHERE file_name NOT IN (SELECT file_name FROM transcription_history);"
        ))
    }

    fn triggers(&self) -> String {
        let mut sql = String::new();
        let entry = mark_sql(ENTRY, &id_of("NEW.file_name"));
        for (name, event) in [("ins", "INSERT"), ("upd", "UPDATE")] {
            sql.push_str(&format!(
                "CREATE TRIGGER spext_sync_th_{name} AFTER {event} ON transcription_history {WHEN_ACTIVE}
                 BEGIN {} {entry} END;\n",
                ensure_id_sql("NEW.file_name")
            ));
        }
        // 行没了 = 本机忘掉（不传播）
        sql.push_str(&format!(
            "CREATE TRIGGER spext_sync_th_del AFTER DELETE ON transcription_history {WHEN_LOCAL}
             BEGIN
               UPDATE spext_sync_rows SET gone = 1 WHERE coll IN ('{ENTRY}', '{ENTRY_EDIT}')
                 AND key = (SELECT id FROM spext_sync_entry_ids WHERE file_name = OLD.file_name) AND deleted = 0
                 AND NOT EXISTS (SELECT 1 FROM spext_sync_dirty d WHERE d.coll = '{ENTRY}' AND d.key = spext_sync_rows.key AND d.tomb = 1);
               DELETE FROM spext_sync_dirty WHERE coll IN ('{ENTRY}', '{ENTRY_EDIT}') AND tomb = 0
                 AND key = (SELECT id FROM spext_sync_entry_ids WHERE file_name = OLD.file_name);
               {}
               {}
             END;\n",
            RETIRE_SQL.replace("{F}", "OLD.file_name"),
            // 附属的行也删掉（应用的 prune_orphans 迟早也会删；这里立刻删，免得同名的新条目接上旧的改后文本）。
            // 映射已经挪走，附属表自己的触发器找不到 id，不会再记脏。
            SIDE_TABLES
                .iter()
                .map(|(t, _, _)| format!("DELETE FROM {t} WHERE file_name = OLD.file_name;"))
                .chain(std::iter::once(
                    "DELETE FROM spext_entry_edits WHERE file_name = OLD.file_name;".to_string()
                ))
                .collect::<Vec<_>>()
                .join(" ")
        ));
        for (table, _, _) in SIDE_TABLES {
            for (name, event, row) in [
                ("ins", "INSERT", "NEW"),
                ("upd", "UPDATE", "NEW"),
                ("del", "DELETE", "OLD"),
            ] {
                sql.push_str(&format!(
                    "CREATE TRIGGER spext_sync_{table}_{name} AFTER {event} ON {table} {WHEN_ACTIVE}
                     BEGIN {} END;\n",
                    mark_sql(ENTRY, &id_of(&format!("{row}.file_name")))
                ));
            }
        }
        let edit = mark_sql(ENTRY_EDIT, &id_of("NEW.file_name"));
        for (name, event) in [("ins", "INSERT"), ("upd", "UPDATE")] {
            sql.push_str(&format!(
                "CREATE TRIGGER spext_sync_edits_{name} AFTER {event} ON spext_entry_edits {WHEN_ACTIVE}
                 BEGIN {} {edit} END;\n",
                ensure_id_sql("NEW.file_name")
            ));
        }
        sql
    }

    fn enroll(&self, conn: &Connection) -> Result<()> {
        // 每一行都分配同步 id
        let mut stmt =
            conn.prepare("SELECT file_name FROM transcription_history WHERE file_name NOT IN (SELECT file_name FROM spext_sync_entry_ids)")?;
        let missing: Vec<String> = stmt
            .query_map([], |r| r.get(0))?
            .collect::<Result<Vec<_>>>()?;
        drop(stmt);
        let mut ins =
            conn.prepare("INSERT INTO spext_sync_entry_ids (file_name, id) VALUES (?1, ?2)")?;
        for f in missing {
            ins.execute(params![f, uuid::Uuid::now_v7().to_string()])?;
        }
        // 没有版本的行：按创建时间（秒）定版本
        conn.execute(
            &format!(
                "INSERT INTO spext_sync_dirty (coll, key, ver)
                 SELECT '{ENTRY}', m.id, {} FROM transcription_history h
                 JOIN spext_sync_entry_ids m ON m.file_name = h.file_name
                 WHERE NOT EXISTS (SELECT 1 FROM spext_sync_rows r WHERE r.coll = '{ENTRY}' AND r.key = m.id)
                 ON CONFLICT(coll, key) DO NOTHING",
                // 时间是远端也能写进来的值：先夹住再乘，免得溢出
                ver_of_ms_sql("MIN(MAX(h.timestamp, 0), 70368744177) * 1000")
            ),
            [],
        )?;
        conn.execute(
            &format!(
                "INSERT INTO spext_sync_dirty (coll, key, ver)
                 SELECT '{ENTRY_EDIT}', m.id, {} FROM spext_entry_edits e
                 JOIN spext_sync_entry_ids m ON m.file_name = e.file_name
                 JOIN transcription_history h ON h.file_name = e.file_name
                 WHERE NOT EXISTS (SELECT 1 FROM spext_sync_rows r WHERE r.coll = '{ENTRY_EDIT}' AND r.key = m.id)
                 ON CONFLICT(coll, key) DO NOTHING",
                ver_of_ms_sql("e.updated_at")
            ),
            [],
        )?;
        Ok(())
    }

    fn load(&self, conn: &Connection, coll: &str, key: &str) -> Result<Loaded> {
        match coll {
            ENTRY => Self::load_entry(conn, key),
            ENTRY_EDIT => Self::load_edit(conn, key),
            _ => Ok(Loaded::Forget),
        }
    }

    fn apply(
        &self,
        conn: &Connection,
        coll: &str,
        key: &str,
        body: Option<&Value>,
        fx: &mut ApplyEffects,
    ) -> Result<Applied> {
        match coll {
            ENTRY => Self::apply_entry(conn, key, body, fx),
            ENTRY_EDIT => Self::apply_edit(conn, key, body),
            _ => Ok(Applied::Skip),
        }
    }
}

/// Handy 建 history.db 的语句（和 src-tauri/src/managers/history.rs 的迁移 + 后加的列一致），测试用。
pub const HANDY_SCHEMA_FOR_TESTS: &str = "
CREATE TABLE IF NOT EXISTS transcription_history (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    file_name TEXT NOT NULL,
    timestamp INTEGER NOT NULL,
    saved BOOLEAN NOT NULL DEFAULT 0,
    title TEXT NOT NULL,
    transcription_text TEXT NOT NULL,
    post_processed_text TEXT,
    post_process_prompt TEXT,
    post_process_requested BOOLEAN NOT NULL DEFAULT 0,
    source_name TEXT,
    language TEXT,
    language_source TEXT
);
PRAGMA user_version = 4;
";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entry_ids_and_file_names_are_validated() {
        assert!(is_entry_id("0190a0a0-0000-7000-8000-000000000001"));
        for bad in [
            "",
            "../../x",
            "0190A0A0-0000-7000-8000-000000000001",
            "0190a0a0000070008000000000000001",
            "{0190a0a0-0000-7000-8000-000000000001}",
            "0190a0a0-0000-7000-8000-00000000000/",
        ] {
            assert!(!is_entry_id(bad), "{bad}");
        }
        for ok in [
            "handy-1760000000.wav",
            "sync-0190a0a0-0000-7000-8000-000000000001.wav",
            "a_b-c.WAV",
        ] {
            assert!(is_safe_file_name(ok), "{ok}");
        }
        for bad in [
            "",
            ".",
            "..",
            ".hidden",
            "../../../../etc/x",
            "/etc/passwd",
            "C:\\Windows\\x.wav",
            "C:x.wav",
            "a/b.wav",
            "a\\b.wav",
            "a..b.wav",
            "a\0b.wav",
            "a b.wav",
            "会话.wav",
            "CON",
            "nul.wav",
            "com1.wav",
            "LPT9.txt",
            &"a".repeat(101),
        ] {
            assert!(!is_safe_file_name(bad), "{bad:?}");
        }
        assert!(is_safe_file_name("console.wav"));
        assert!(is_safe_file_name("com10.wav"));
    }
}
