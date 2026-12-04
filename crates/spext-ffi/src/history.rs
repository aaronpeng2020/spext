//! iOS 的历史（`history.db`）。
//!
//! 表结构和桌面端**一模一样**：Handy 的 `transcription_history` 加 SPEXT 的 `spext_entry_*`。
//! 这样 `spext-sync` 的历史适配器（`local/history.rs`）、触发器、合并规则一行不改就能用，
//! 两端的同步记录完全一样（设计见 docs/m6.md「历史」）。
//!
//! - `file_name` 是本地键：桌面端是 `handy-<秒>.wav`，iOS 是 `spext-ios-<毫秒>-<随机>.wav`。iOS 不存录音。
//! - `transcription_text` 存**规则层结果**（和桌面端一样，学习时它是「原文 R」），`post_processed_text` 存校正 / 翻译后的输出。
//! - 用户删除（[`HistoryStore::delete`]）会传播到别的设备；保留期清理（[`HistoryStore::forget_older_than`]）只是本机忘掉。
//! - 连接懒打开、可以 `close()`，WAL 模式，busy timeout 5 秒；主应用和键盘可以同时打开。

use rusqlite::{params, Connection, OptionalExtension, Row, Transaction, TransactionBehavior};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

/// iOS 这份库自己的表结构版本（`PRAGMA user_version`）。
const SCHEMA_VERSION: i64 = 1;

/// 建表语句：列和桌面端一致（Handy 的 `managers/history.rs` 迁移后的列、SPEXT 的
/// `spext/history.rs`、`entries.rs`、`translate.rs`，以及 `spext-sync` 的 `local/history.rs`）。
/// 改了任何一边都要对一下，`tests::schema_matches_the_desktop` 会查。
pub(crate) const SCHEMA: &str = "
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
-- 和同步适配器建的是同一个索引（同名，IF NOT EXISTS），按 file_name 找行
CREATE INDEX IF NOT EXISTS spext_sync_th_file ON transcription_history (file_name);
";

/// 改后文本从哪来（和桌面端的 `entries.rs` 一样）。
pub const EDIT_SOURCE_HISTORY: &str = "history";
pub const EDIT_SOURCE_FIX_LAST: &str = "fix_last";
pub const EDIT_SOURCE_PASTE_ORIGINAL: &str = "paste_original";

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Error)]
pub enum HistoryError {
    /// 输入不合法（`empty`：文本是空的；`not_found`：没有这条）
    Invalid {
        code: String,
    },
    Db {
        message: String,
    },
}

impl std::fmt::Display for HistoryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Invalid { code } => write!(f, "invalid input: {code}"),
            Self::Db { message } => write!(f, "history database error: {message}"),
        }
    }
}

impl std::error::Error for HistoryError {}

impl From<rusqlite::Error> for HistoryError {
    fn from(e: rusqlite::Error) -> Self {
        Self::Db {
            message: e.to_string(),
        }
    }
}

type Result<T> = std::result::Result<T, HistoryError>;

/// 这条是用哪个模式输入的。
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct HistoryMode {
    pub id: String,
    pub name: String,
}

/// 校正的结果（`finishCorrection` 返回的 `status`、`reason`）。
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct HistoryCorrection {
    pub status: String,
    pub reason: Option<String>,
    pub latency_ms: Option<u64>,
}

/// 识别引擎：`engine` 是 `local` / `online`。
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct HistoryAsr {
    pub engine: String,
    pub provider: Option<String>,
    pub model: Option<String>,
    pub error: Option<String>,
    pub latency_ms: Option<u64>,
}

/// 语音翻译的结果：`status` 是 `translated` / `same_language` / `fallback`。
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct HistoryTranslation {
    pub target: String,
    pub source_lang: Option<String>,
    pub status: String,
    pub reason: Option<String>,
    pub latency_ms: Option<u64>,
    pub corrected: bool,
}

/// 要存的一条听写。
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct NewHistoryEntry {
    /// 秒；0 表示现在
    pub timestamp: i64,
    /// 列表里显示的标题（桌面端是本地化的时间），可以是空串
    pub title: String,
    /// 规则层结果（学习时的「原文」）
    pub transcription_text: String,
    /// 校正 / 翻译后的输出；没走 LLM 时为空
    pub post_processed_text: Option<String>,
    /// 这次请求的系统消息
    pub post_process_prompt: Option<String>,
    pub post_process_requested: bool,
    /// 在哪个应用里输入的（键盘拿得到时）
    pub source_name: Option<String>,
    /// 识别出的语言
    pub language: Option<String>,
    pub language_source: Option<String>,
    pub mode: Option<HistoryMode>,
    pub correction: Option<HistoryCorrection>,
    pub asr: Option<HistoryAsr>,
    pub translation: Option<HistoryTranslation>,
}

/// 一条历史。
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct HistoryEntry {
    /// 本机的行号（每台设备各自编，不同步）
    pub id: i64,
    /// 本地键：学习、改字、删除都用它
    pub file_name: String,
    /// 秒
    pub timestamp: i64,
    pub saved: bool,
    pub title: String,
    pub transcription_text: String,
    pub post_processed_text: Option<String>,
    pub post_process_prompt: Option<String>,
    pub source_name: Option<String>,
    pub language: Option<String>,
    /// 用户改后的文本
    pub edited_text: Option<String>,
    /// `history` / `fix_last` / `paste_original`
    pub edit_source: Option<String>,
    /// 用户最终拿到的文本：改后 > 输出 > 规则层结果
    pub final_text: String,
    pub mode: Option<HistoryMode>,
    pub correction: Option<HistoryCorrection>,
    pub asr: Option<HistoryAsr>,
    pub translation: Option<HistoryTranslation>,
}

/// 保存一次修改的结果。`learn`：要接着调 `Lexicon.learnFromEdit(entry, rules, output, user)`；
/// `forget`：改回了输出，要调 `Lexicon.forget(entry)`；翻译过的条目两个都是假（改的是译文，不学）。
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct EditResult {
    pub file_name: String,
    pub rules: String,
    pub output: String,
    pub user: String,
    pub learn: bool,
    pub forget: bool,
}

/// 词库统计、联想检索用的一条文本。
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct HistoryText {
    pub id: i64,
    pub text: String,
}

/// 历史库。见模块说明。
#[derive(uniffi::Object)]
pub struct HistoryStore {
    path: PathBuf,
    conn: Mutex<Option<Connection>>,
}

const SELECT: &str =
    "SELECT h.id, h.file_name, h.timestamp, h.saved, h.title, h.transcription_text,
        h.post_processed_text, h.post_process_prompt, h.source_name, h.language,
        e.edited_text, e.source,
        m.mode_id, m.mode_name,
        c.status, c.reason, c.latency_ms,
        a.engine, a.provider, a.model, a.error, a.latency_ms,
        t.target, t.source_lang, t.status, t.reason, t.latency_ms, t.corrected
     FROM transcription_history h
     LEFT JOIN spext_entry_edits e ON e.file_name = h.file_name AND e.deleted = 0
     LEFT JOIN spext_entry_modes m ON m.file_name = h.file_name
     LEFT JOIN spext_entry_corrections c ON c.file_name = h.file_name
     LEFT JOIN spext_entry_asr a ON a.file_name = h.file_name
     LEFT JOIN spext_entry_translations t ON t.file_name = h.file_name";

fn opt_u64(r: &Row, i: usize) -> rusqlite::Result<Option<u64>> {
    Ok(r.get::<_, Option<i64>>(i)?.map(|v| v.max(0) as u64))
}

fn entry_of(r: &Row) -> rusqlite::Result<HistoryEntry> {
    let transcription_text: String = r.get(5)?;
    let post_processed_text: Option<String> = r.get(6)?;
    let edited_text: Option<String> = r.get(10)?;
    let final_text = [edited_text.as_deref(), post_processed_text.as_deref()]
        .into_iter()
        .flatten()
        .find(|s| !s.is_empty())
        .unwrap_or(&transcription_text)
        .to_string();
    Ok(HistoryEntry {
        id: r.get(0)?,
        file_name: r.get(1)?,
        timestamp: r.get(2)?,
        saved: r.get(3)?,
        title: r.get(4)?,
        post_process_prompt: r.get(7)?,
        source_name: r.get(8)?,
        language: r.get(9)?,
        edit_source: r.get(11)?,
        mode: match (
            r.get::<_, Option<String>>(12)?,
            r.get::<_, Option<String>>(13)?,
        ) {
            (Some(id), Some(name)) => Some(HistoryMode { id, name }),
            _ => None,
        },
        correction: r
            .get::<_, Option<String>>(14)?
            .map(|status| -> rusqlite::Result<_> {
                Ok(HistoryCorrection {
                    status,
                    reason: r.get(15)?,
                    latency_ms: opt_u64(r, 16)?,
                })
            })
            .transpose()?,
        asr: r
            .get::<_, Option<String>>(17)?
            .map(|engine| -> rusqlite::Result<_> {
                Ok(HistoryAsr {
                    engine,
                    provider: r.get(18)?,
                    model: r.get(19)?,
                    error: r.get(20)?,
                    latency_ms: opt_u64(r, 21)?,
                })
            })
            .transpose()?,
        translation: r
            .get::<_, Option<String>>(22)?
            .map(|target| -> rusqlite::Result<_> {
                Ok(HistoryTranslation {
                    target,
                    source_lang: r.get(23)?,
                    status: r.get(24)?,
                    reason: r.get(25)?,
                    latency_ms: opt_u64(r, 26)?,
                    corrected: r.get::<_, Option<i64>>(27)?.unwrap_or(0) != 0,
                })
            })
            .transpose()?,
        transcription_text,
        post_processed_text,
        edited_text,
        final_text,
    })
}

/// 打开（没有就建）一个库：WAL、busy timeout、建表。
pub(crate) fn open_conn(path: &std::path::Path) -> rusqlite::Result<Connection> {
    let conn = Connection::open(path)?;
    conn.busy_timeout(Duration::from_secs(5))?;
    conn.pragma_update(None, "journal_mode", "WAL")?;
    let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if version < SCHEMA_VERSION {
        // 先拿写锁再核对：主应用和键盘可能同时第一次打开
        let tx = write_tx(&conn)?;
        let now: i64 = tx.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if now < SCHEMA_VERSION {
            tx.execute_batch(&format!("{SCHEMA} PRAGMA user_version = {SCHEMA_VERSION};"))?;
        }
        tx.commit()?;
    }
    Ok(conn)
}

/// 写事务：一开始就拿写锁（`BEGIN IMMEDIATE`），等锁时走 busy timeout。
/// 延迟事务先读后写时，别的进程在中间提交过就会直接 `SQLITE_BUSY`（见 `Store::transaction` 的说明）。
fn write_tx(conn: &Connection) -> rusqlite::Result<Transaction<'_>> {
    Transaction::new_unchecked(conn, TransactionBehavior::Immediate)
}

fn new_file_name(now_ms: i64) -> String {
    let id = uuid::Uuid::now_v7().simple().to_string();
    format!("spext-ios-{now_ms}-{}.wav", &id[id.len() - 6..])
}

fn like_pattern(q: &str) -> String {
    let escaped = q
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_");
    format!("%{escaped}%")
}

impl HistoryStore {
    fn lock(&self) -> MutexGuard<'_, Option<Connection>> {
        self.conn.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn with<T>(&self, f: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        let mut g = self.lock();
        if g.is_none() {
            *g = Some(open_conn(&self.path)?);
        }
        match g.as_ref() {
            Some(c) => f(c),
            None => Err(HistoryError::Db {
                message: "not open".into(),
            }),
        }
    }

    /// 用户最终拿到的文本，最近的 `limit` 条，旧的在前（联想检索用）。
    pub(crate) fn recent_final_texts(&self, limit: u32) -> Result<Vec<String>> {
        self.with(|c| {
            let mut stmt = c.prepare(
                "SELECT text FROM (
                   SELECT h.id, COALESCE(NULLIF(e.edited_text, ''), NULLIF(h.post_processed_text, ''), h.transcription_text) AS text
                   FROM transcription_history h
                   LEFT JOIN spext_entry_edits e ON e.file_name = h.file_name AND e.deleted = 0
                   ORDER BY h.id DESC LIMIT ?1)
                 ORDER BY id",
            )?;
            let rows = stmt.query_map(params![limit], |r| r.get(0))?;
            Ok(rows.collect::<rusqlite::Result<Vec<String>>>()?)
        })
    }
}

#[uniffi::export]
impl HistoryStore {
    /// 打开（没有就建）历史库。
    #[uniffi::constructor]
    pub fn open(path: String) -> Result<Arc<Self>> {
        let me = Self {
            path: PathBuf::from(path),
            conn: Mutex::new(None),
        };
        me.with(|_| Ok(()))?;
        Ok(Arc::new(me))
    }

    /// 释放数据库连接（iOS 进入后台、键盘消失时调）。之后的调用会自动重开。
    pub fn close(&self) {
        *self.lock() = None;
    }

    pub fn is_open(&self) -> bool {
        self.lock().is_some()
    }

    /// 存一条听写，返回存好的（含 `file_name`）。一个事务里写完主表和附属表。
    pub fn add(&self, entry: NewHistoryEntry) -> Result<HistoryEntry> {
        if entry.transcription_text.trim().is_empty()
            && entry
                .post_processed_text
                .as_deref()
                .is_none_or(|s| s.trim().is_empty())
        {
            return Err(HistoryError::Invalid {
                code: "empty".into(),
            });
        }
        let now = spext_core::lexicon::now_ms();
        let file_name = new_file_name(now);
        let ts = if entry.timestamp > 0 {
            entry.timestamp
        } else {
            now / 1000
        };
        self.with(|c| {
            let tx = write_tx(c)?;
            tx.execute(
                "INSERT INTO transcription_history (file_name, timestamp, saved, title, transcription_text,
                    post_processed_text, post_process_prompt, post_process_requested, source_name, language, language_source)
                 VALUES (?1, ?2, 0, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                params![
                    file_name,
                    ts,
                    entry.title,
                    entry.transcription_text,
                    entry.post_processed_text,
                    entry.post_process_prompt,
                    entry.post_process_requested,
                    entry.source_name,
                    entry.language,
                    entry.language_source,
                ],
            )?;
            if let Some(m) = &entry.mode {
                tx.execute(
                    "INSERT OR REPLACE INTO spext_entry_modes (file_name, mode_id, mode_name) VALUES (?1, ?2, ?3)",
                    params![file_name, m.id, m.name],
                )?;
            }
            if let Some(x) = &entry.correction {
                tx.execute(
                    "INSERT OR REPLACE INTO spext_entry_corrections (file_name, status, reason, latency_ms) VALUES (?1, ?2, ?3, ?4)",
                    params![file_name, x.status, x.reason, x.latency_ms.map(|v| v as i64)],
                )?;
            }
            if let Some(x) = &entry.asr {
                tx.execute(
                    "INSERT OR REPLACE INTO spext_entry_asr (file_name, engine, provider, model, error, latency_ms) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    params![file_name, x.engine, x.provider, x.model, x.error, x.latency_ms.map(|v| v as i64)],
                )?;
            }
            if let Some(x) = &entry.translation {
                tx.execute(
                    "INSERT OR REPLACE INTO spext_entry_translations (file_name, target, source_lang, status, reason, latency_ms, corrected)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                    params![file_name, x.target, x.source_lang, x.status, x.reason, x.latency_ms.map(|v| v as i64), x.corrected],
                )?;
            }
            tx.commit()?;
            Ok(())
        })?;
        self.get(file_name)?.ok_or(HistoryError::Invalid {
            code: "not_found".into(),
        })
    }

    pub fn get(&self, file_name: String) -> Result<Option<HistoryEntry>> {
        self.with(|c| {
            Ok(c.query_row(
                &format!("{SELECT} WHERE h.file_name = ?1 ORDER BY h.id DESC LIMIT 1"),
                params![file_name],
                entry_of,
            )
            .optional()?)
        })
    }

    /// 最近的一条（「修正上一句」用）。
    pub fn latest(&self) -> Result<Option<HistoryEntry>> {
        Ok(self.list(0, 1, None)?.into_iter().next())
    }

    /// 新的在前，从第 `offset` 条起取 `limit` 条。`query` 在规则层结果、输出、改后三份文本里找（子串，英文不分大小写）。
    pub fn list(
        &self,
        offset: u32,
        limit: u32,
        query: Option<String>,
    ) -> Result<Vec<HistoryEntry>> {
        let q = query.filter(|q| !q.trim().is_empty());
        self.with(|c| {
            let rows = match &q {
                Some(q) => {
                    let pat = like_pattern(q.trim());
                    let mut stmt = c.prepare(&format!(
                        "{SELECT} WHERE h.transcription_text LIKE ?1 ESCAPE '\\'
                            OR h.post_processed_text LIKE ?1 ESCAPE '\\'
                            OR e.edited_text LIKE ?1 ESCAPE '\\'
                         ORDER BY h.timestamp DESC, h.id DESC LIMIT ?2 OFFSET ?3"
                    ))?;
                    let rows = stmt.query_map(params![pat, limit, offset], entry_of)?;
                    rows.collect::<rusqlite::Result<Vec<_>>>()?
                }
                None => {
                    let mut stmt = c.prepare(&format!(
                        "{SELECT} ORDER BY h.timestamp DESC, h.id DESC LIMIT ?1 OFFSET ?2"
                    ))?;
                    let rows = stmt.query_map(params![limit, offset], entry_of)?;
                    rows.collect::<rusqlite::Result<Vec<_>>>()?
                }
            };
            Ok(rows)
        })
    }

    pub fn count(&self) -> Result<u64> {
        self.with(|c| {
            Ok(
                c.query_row("SELECT COUNT(*) FROM transcription_history", [], |r| {
                    r.get::<_, i64>(0)
                })? as u64,
            )
        })
    }

    /// 保存用户改后的文本（`source`：`history` / `fix_last` / `paste_original`）。和输出一样（改回去了）等于删掉改后的版本。
    /// 返回学习要的三段文本和接下来该调什么（见 [`EditResult`]）。
    pub fn set_edited(
        &self,
        file_name: String,
        text: String,
        source: String,
    ) -> Result<EditResult> {
        let text = text.trim_end_matches(['\n', '\r']).to_string();
        if text.trim().is_empty() {
            return Err(HistoryError::Invalid {
                code: "empty".into(),
            });
        }
        self.with(|c| {
            let (rules, output, translated): (String, String, bool) = c
                .query_row(
                    "SELECT h.transcription_text, COALESCE(NULLIF(h.post_processed_text, ''), h.transcription_text),
                        EXISTS (SELECT 1 FROM spext_entry_translations t WHERE t.file_name = h.file_name AND t.status = 'translated')
                     FROM transcription_history h WHERE h.file_name = ?1 ORDER BY h.id DESC LIMIT 1",
                    params![file_name],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .optional()?
                .ok_or(HistoryError::Invalid {
                    code: "not_found".into(),
                })?;
            let now = spext_core::lexicon::now_ms();
            let reverted = text == output;
            if reverted {
                c.execute(
                    "UPDATE spext_entry_edits SET deleted = 1, updated_at = ?2 WHERE file_name = ?1 AND deleted = 0",
                    params![file_name, now],
                )?;
            } else {
                c.execute(
                    "INSERT INTO spext_entry_edits (file_name, id, edited_text, source, created_at, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?5)
                     ON CONFLICT(file_name) DO UPDATE SET edited_text = excluded.edited_text, source = excluded.source,
                        updated_at = excluded.updated_at, deleted = 0",
                    params![file_name, uuid::Uuid::now_v7().to_string(), text, source, now],
                )?;
            }
            Ok(EditResult {
                file_name: file_name.clone(),
                learn: !reverted && !translated,
                forget: reverted && !translated,
                rules,
                output,
                user: text,
            })
        })
    }

    /// 收藏 / 取消收藏（保留期清理不删收藏的）。
    pub fn set_saved(&self, file_name: String, saved: bool) -> Result<()> {
        self.with(|c| {
            c.execute(
                "UPDATE transcription_history SET saved = ?2 WHERE file_name = ?1",
                params![file_name, saved],
            )?;
            Ok(())
        })
    }

    /// 用户删除一条：同步开着时传播到别的设备（`spext_sync::hooks::entry_deleted`）。
    /// 返回删了没有。之后应调 `Lexicon.forget(fileName)` 撤回从它学到的。
    pub fn delete(&self, file_name: String) -> Result<bool> {
        self.with(|c| {
            let tx = write_tx(c)?;
            spext_sync::hooks::entry_deleted(&tx, &file_name)?;
            let n = tx.execute(
                "DELETE FROM transcription_history WHERE file_name = ?1",
                params![file_name],
            )?;
            tx.commit()?;
            Ok(n > 0)
        })
    }

    /// 保留期清理：删掉早于 `before_timestamp`（秒）的、没收藏的条目。**只是本机忘掉，不传播**。返回删了几条。
    pub fn forget_older_than(&self, before_timestamp: i64) -> Result<u64> {
        self.with(|c| {
            Ok(c.execute(
                "DELETE FROM transcription_history WHERE timestamp < ?1 AND saved = 0",
                params![before_timestamp],
            )? as u64)
        })
    }

    /// 行号大于 `after_id` 的记录，旧的在前（词库统计用）。每条是用户最终拿到的文本；
    /// 翻译过的用原文（译文不是说话人的用词），和桌面端一样。
    pub fn texts_since(&self, after_id: i64) -> Result<Vec<HistoryText>> {
        self.with(|c| {
            let mut stmt = c.prepare(
                "SELECT h.id, CASE WHEN EXISTS (SELECT 1 FROM spext_entry_translations t
                         WHERE t.file_name = h.file_name AND t.status = 'translated')
                     THEN h.transcription_text
                     ELSE COALESCE(NULLIF(h.post_processed_text, ''), h.transcription_text) END
                 FROM transcription_history h WHERE h.id > ?1 ORDER BY h.id",
            )?;
            let rows = stmt.query_map(params![after_id], |r| {
                Ok(HistoryText {
                    id: r.get(0)?,
                    text: r.get(1)?,
                })
            })?;
            Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(text: &str) -> NewHistoryEntry {
        NewHistoryEntry {
            timestamp: 0,
            title: String::new(),
            transcription_text: text.into(),
            post_processed_text: Some(format!("{text}。")),
            post_process_prompt: Some("sys".into()),
            post_process_requested: true,
            source_name: None,
            language: Some("zh".into()),
            language_source: None,
            mode: Some(HistoryMode {
                id: "correct".into(),
                name: "听写并校正".into(),
            }),
            correction: Some(HistoryCorrection {
                status: "corrected".into(),
                reason: None,
                latency_ms: Some(420),
            }),
            asr: Some(HistoryAsr {
                engine: "local".into(),
                provider: None,
                model: Some("sensevoice-small".into()),
                error: None,
                latency_ms: Some(80),
            }),
            translation: None,
        }
    }

    #[test]
    fn add_list_edit_delete() {
        let dir = tempfile::tempdir().unwrap();
        let h = HistoryStore::open(dir.path().join("history.db").to_string_lossy().into()).unwrap();
        let a = h.add(sample("我们明天开会")).unwrap();
        assert!(a.file_name.starts_with("spext-ios-"));
        assert_eq!(a.final_text, "我们明天开会。");
        assert_eq!(a.correction.as_ref().unwrap().latency_ms, Some(420));
        let b = h.add(sample("这个会画太长了")).unwrap();
        assert_ne!(a.file_name, b.file_name);
        assert_eq!(h.count().unwrap(), 2);
        assert_eq!(h.list(0, 10, Some("会画".into())).unwrap().len(), 1);
        assert_eq!(h.list(0, 10, Some("%".into())).unwrap().len(), 0);

        let e = h
            .set_edited(
                b.file_name.clone(),
                "这个会话太长了。".into(),
                "history".into(),
            )
            .unwrap();
        assert!(e.learn && !e.forget);
        assert_eq!(e.rules, "这个会画太长了");
        assert_eq!(
            h.get(b.file_name.clone()).unwrap().unwrap().final_text,
            "这个会话太长了。"
        );
        let back = h
            .set_edited(
                b.file_name.clone(),
                "这个会画太长了。".into(),
                "history".into(),
            )
            .unwrap();
        assert!(back.forget);
        assert_eq!(
            h.get(b.file_name.clone()).unwrap().unwrap().edited_text,
            None
        );

        assert_eq!(h.texts_since(0).unwrap().len(), 2);
        assert!(h.delete(a.file_name.clone()).unwrap());
        assert_eq!(h.count().unwrap(), 1);
        h.close();
        assert!(!h.is_open());
        assert_eq!(h.count().unwrap(), 1);
        assert!(h.is_open());
    }

    /// 列名和桌面端（Handy 迁移后 + SPEXT 附属表）一致：同步适配器靠它。
    #[test]
    fn schema_matches_the_desktop() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(SCHEMA).unwrap();
        let cols = |t: &str| -> Vec<String> {
            c.prepare(&format!("SELECT name FROM pragma_table_info('{t}')"))
                .unwrap()
                .query_map([], |r| r.get(0))
                .unwrap()
                .collect::<rusqlite::Result<Vec<String>>>()
                .unwrap()
        };
        assert_eq!(
            cols("transcription_history"),
            [
                "id",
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
                "language_source"
            ]
        );
        assert_eq!(
            cols("spext_entry_translations"),
            [
                "file_name",
                "target",
                "source_lang",
                "status",
                "reason",
                "latency_ms",
                "corrected"
            ]
        );
    }
}
