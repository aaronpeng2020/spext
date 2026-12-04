//! 历史面板（M2 工作包 2）：用户改过的文本、搜索和筛选、分页，设计见 docs/m2.md「工作包 2」。
//!
//! 一条历史有三份文本：原文 R（Handy 的 `transcription_text`，规则层结果）、输出 L（`post_processed_text`，
//! LLM 校正后）、改后 U（这里的 `spext_entry_edits`）。和工作包 3、4、6 一样，不改 Handy 的历史表，
//! 在同一个 history.db 里另建表、按录音文件名关联（理由见 `history.rs` 开头）。表结构按以后多端同步的
//! 要求（PLAN 5.5、5.6）：UUIDv7、更新时间、删除标记。
//!
//! 取一页用 SPEXT 自己的查询（[`get_spext_history_page`]）：没有筛选时和 Handy 的 `get_history_entries`
//! 一样（按 id 的游标分页），另外带回每条的改后文本、录音文件还在不在。

use crate::language_detection::LanguageSource;
use crate::managers::history::HistoryEntry;
use log::{info, warn};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use specta::Type;
use std::path::Path;
use tauri::AppHandle;

pub(super) const EDITS_SQL: &str = "CREATE TABLE IF NOT EXISTS spext_entry_edits (
    file_name TEXT PRIMARY KEY,
    id TEXT NOT NULL,
    edited_text TEXT NOT NULL,
    source TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    deleted INTEGER NOT NULL DEFAULT 0
)";

/// 改后文本从哪来。
pub const SOURCE_HISTORY: &str = "history";
pub const SOURCE_FIX_LAST: &str = "fix_last";
pub const SOURCE_PASTE_ORIGINAL: &str = "paste_original";

/// 一页最多多少条（和 Handy 的上限一样）。
const MAX_PAGE: u32 = 100;

/// 历史面板的筛选。都不填就是全部。
#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq, Type)]
#[serde(default)]
pub struct HistoryFilter {
    /// 在原文、输出、改后三份文本里找（不分大小写，子串）
    pub query: Option<String>,
    /// 时间范围（秒，含 from、不含 to）
    pub from: Option<i64>,
    pub to: Option<i64>,
    /// 只看某个模式输入的
    pub mode_id: Option<String>,
    /// 只看改过的
    pub edited_only: bool,
}

impl HistoryFilter {
    fn active(&self) -> bool {
        self.query.as_deref().is_some_and(|q| !q.trim().is_empty())
            || self.from.is_some()
            || self.to.is_some()
            || self.mode_id.is_some()
            || self.edited_only
    }
}

/// 一条历史在 SPEXT 这边的信息。
#[derive(Serialize, Debug, Clone, PartialEq, Eq, Type)]
pub struct SpextEntryExtra {
    pub file_name: String,
    /// 用户改后的文本（没改过为空）
    pub edited_text: Option<String>,
    /// `history` / `fix_last` / `paste_original`
    pub edit_source: Option<String>,
    /// 录音文件还在（录音按期限清理后为 false：不显示播放器，不能重新转写）
    pub audio: bool,
    /// 这条是别的设备同步过来的（录音不同步，所以没有录音；M5）
    pub remote: bool,
}

#[derive(Serialize, Debug, Clone, Type)]
pub struct SpextHistoryPage {
    pub entries: Vec<HistoryEntry>,
    pub extras: Vec<SpextEntryExtra>,
    pub has_more: bool,
    /// 有筛选时匹配的总条数（没有筛选时为空，不数）
    pub total: Option<u32>,
}

fn like_pattern(q: &str) -> String {
    let mut p = String::from("%");
    for c in q.trim().chars() {
        if matches!(c, '%' | '_' | '\\') {
            p.push('\\');
        }
        p.push(c);
    }
    p.push('%');
    p
}

const SELECT: &str =
    "SELECT h.id, h.file_name, h.timestamp, h.saved, h.title, h.transcription_text,
        h.post_processed_text, h.post_process_prompt, h.post_process_requested, h.source_name,
        h.language, h.language_source, e.edited_text, e.source
    FROM transcription_history h
    LEFT JOIN spext_entry_edits e ON e.file_name = h.file_name AND e.deleted = 0
    LEFT JOIN spext_entry_modes m ON m.file_name = h.file_name";

/// 筛选条件（参数从 ?2 开始；?1 是游标）。
const WHERE: &str = "(?2 IS NULL OR h.transcription_text LIKE ?2 ESCAPE '\\'
        OR h.post_processed_text LIKE ?2 ESCAPE '\\' OR e.edited_text LIKE ?2 ESCAPE '\\')
    AND (?3 IS NULL OR h.timestamp >= ?3)
    AND (?4 IS NULL OR h.timestamp < ?4)
    AND (?5 IS NULL OR m.mode_id = ?5)
    AND (?6 = 0 OR e.edited_text IS NOT NULL)";

fn map_row(
    r: &rusqlite::Row<'_>,
) -> rusqlite::Result<(HistoryEntry, Option<String>, Option<String>)> {
    Ok((
        HistoryEntry {
            id: r.get(0)?,
            file_name: r.get(1)?,
            timestamp: r.get(2)?,
            saved: r.get(3)?,
            title: r.get(4)?,
            transcription_text: r.get(5)?,
            post_processed_text: r.get(6)?,
            post_process_prompt: r.get(7)?,
            post_process_requested: r.get(8)?,
            source_name: r.get(9)?,
            language: r.get(10)?,
            language_source: r
                .get::<_, Option<String>>(11)?
                .as_deref()
                .and_then(LanguageSource::parse),
        },
        r.get(12)?,
        r.get(13)?,
    ))
}

/// 取一页（`cursor`：上一页最后一条的 id）。`recordings`：录音目录（看文件还在不在）。
pub(crate) fn page_in(
    conn: &Connection,
    recordings: &Path,
    cursor: Option<i64>,
    limit: u32,
    filter: &HistoryFilter,
) -> rusqlite::Result<SpextHistoryPage> {
    let limit = limit.clamp(1, MAX_PAGE);
    let q = filter
        .query
        .as_deref()
        .filter(|q| !q.trim().is_empty())
        .map(like_pattern);
    let mode = filter.mode_id.as_deref().filter(|m| !m.is_empty());
    let mut stmt = conn.prepare_cached(&format!(
        "{SELECT} WHERE (?1 IS NULL OR h.id < ?1) AND {WHERE} ORDER BY h.id DESC LIMIT ?7"
    ))?;
    let mut rows = stmt
        .query_map(
            params![
                cursor,
                q,
                filter.from,
                filter.to,
                mode,
                filter.edited_only as i64,
                limit as i64 + 1
            ],
            map_row,
        )?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let has_more = rows.len() > limit as usize;
    rows.truncate(limit as usize);
    let total = if filter.active() {
        Some(conn.query_row(
            &format!(
                "SELECT COUNT(*) FROM transcription_history h
                 LEFT JOIN spext_entry_edits e ON e.file_name = h.file_name AND e.deleted = 0
                 LEFT JOIN spext_entry_modes m ON m.file_name = h.file_name
                 WHERE ?1 IS NULL AND {WHERE}"
            ),
            params![
                Option::<i64>::None,
                q,
                filter.from,
                filter.to,
                mode,
                filter.edited_only as i64
            ],
            |r| r.get::<_, i64>(0),
        )? as u32)
    } else {
        None
    };
    let mut entries = Vec::with_capacity(rows.len());
    let mut extras = Vec::with_capacity(rows.len());
    for (entry, edited_text, edit_source) in rows {
        extras.push(SpextEntryExtra {
            audio: recordings.join(&entry.file_name).exists(),
            file_name: entry.file_name.clone(),
            edited_text,
            edit_source,
            remote: false,
        });
        entries.push(entry);
    }
    // 没有录音的里面，哪些是别的设备同步过来的（同步关着时是空的）
    let no_audio: Vec<String> = extras
        .iter()
        .filter(|x| !x.audio)
        .map(|x| x.file_name.clone())
        .collect();
    let remote = super::sync::remote_entries(conn, &no_audio);
    for x in &mut extras {
        x.remote = remote.contains(&x.file_name);
    }
    Ok(SpextHistoryPage {
        entries,
        extras,
        has_more,
        total,
    })
}

fn recordings_dir(app: &AppHandle) -> Option<std::path::PathBuf> {
    Some(crate::portable::app_data_dir(app).ok()?.join("recordings"))
}

/// 历史页取一页（替换 Handy 的 `get_history_entries`，见 `HistorySettings.tsx`）。
#[tauri::command]
#[specta::specta]
pub fn get_spext_history_page(
    app: AppHandle,
    cursor: Option<i64>,
    limit: u32,
    filter: HistoryFilter,
) -> Result<SpextHistoryPage, String> {
    let conn = super::history::open(&app).ok_or("db")?;
    let dir = recordings_dir(&app).ok_or("db")?;
    page_in(&conn, &dir, cursor, limit, &filter).map_err(|e| {
        warn!("History page: {e}");
        e.to_string()
    })
}

// ---------------------------------------------------------------------------
// 改后的文本
// ---------------------------------------------------------------------------

/// 一条历史的三份文本。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Texts {
    pub file_name: String,
    /// 原文 R
    pub rules: String,
    /// 输出 L（没走 LLM 时等于 R）
    pub output: String,
    /// 改后 U
    pub edited: Option<String>,
}

pub(crate) fn texts_by_id(conn: &Connection, id: i64) -> rusqlite::Result<Option<Texts>> {
    texts_where(conn, "h.id = ?1", params![id])
}

pub(crate) fn texts_by_file(conn: &Connection, file_name: &str) -> rusqlite::Result<Option<Texts>> {
    texts_where(conn, "h.file_name = ?1", params![file_name])
}

fn texts_where(
    conn: &Connection,
    cond: &str,
    p: impl rusqlite::Params,
) -> rusqlite::Result<Option<Texts>> {
    conn.query_row(
        &format!(
            "SELECT h.file_name, h.transcription_text, COALESCE(NULLIF(h.post_processed_text, ''), h.transcription_text),
                    e.edited_text
             FROM transcription_history h
             LEFT JOIN spext_entry_edits e ON e.file_name = h.file_name AND e.deleted = 0
             WHERE {cond} ORDER BY h.id DESC LIMIT 1"
        ),
        p,
        |r| {
            Ok(Texts {
                file_name: r.get(0)?,
                rules: r.get(1)?,
                output: r.get(2)?,
                edited: r.get(3)?,
            })
        },
    )
    .optional()
}

/// 记下改后的文本（同一条再改就覆盖）。
pub(crate) fn write_edit(
    conn: &Connection,
    file_name: &str,
    text: &str,
    source: &str,
) -> rusqlite::Result<()> {
    let now = spext_core::lexicon::now_ms();
    conn.execute(
        "INSERT INTO spext_entry_edits (file_name, id, edited_text, source, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?5)
         ON CONFLICT(file_name) DO UPDATE SET edited_text = excluded.edited_text, source = excluded.source,
            updated_at = excluded.updated_at, deleted = 0",
        params![file_name, uuid::Uuid::now_v7().to_string(), text, source, now],
    )?;
    Ok(())
}

/// 删掉改后的文本（打删除标记）。
pub(crate) fn clear_edit(conn: &Connection, file_name: &str) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE spext_entry_edits SET deleted = 1, updated_at = ?2 WHERE file_name = ?1 AND deleted = 0",
        params![file_name, spext_core::lexicon::now_ms()],
    )?;
    Ok(())
}

/// 保存一次修改：写进历史，然后学习（设置里关了学习就只保存）。和输出一样（改回去了）等于删掉改后的版本。
/// 返回这次学到的东西。
pub(crate) fn save_edit(
    app: &AppHandle,
    conn: &Connection,
    texts: &Texts,
    text: &str,
    source: &str,
) -> Result<super::learning::Learned, String> {
    let text = text.trim_end_matches(['\n', '\r']);
    if text.trim().is_empty() {
        return Err("empty".into());
    }
    if text == texts.output {
        clear_edit(conn, &texts.file_name).map_err(|e| e.to_string())?;
        super::learning::forget(&texts.file_name);
        return Ok(super::learning::Learned::default());
    }
    write_edit(conn, &texts.file_name, text, source).map_err(|e| e.to_string())?;
    info!("History edit saved ({source})");
    Ok(super::learning::learn(
        app,
        &texts.file_name,
        &texts.rules,
        &texts.output,
        text,
    ))
}

/// 历史面板里保存一条的修改。
#[tauri::command]
#[specta::specta]
pub fn save_history_edit(
    app: AppHandle,
    id: i64,
    text: String,
) -> Result<super::learning::Learned, String> {
    let conn = super::history::open(&app).ok_or("db")?;
    let texts = texts_by_id(&conn, id)
        .map_err(|e| e.to_string())?
        .ok_or("not_found")?;
    save_edit(&app, &conn, &texts, &text, SOURCE_HISTORY)
}

/// 历史面板里「恢复」：删掉改后的版本，撤回从这条学到的。
#[tauri::command]
#[specta::specta]
pub fn clear_history_edit(app: AppHandle, id: i64) -> Result<(), String> {
    let conn = super::history::open(&app).ok_or("db")?;
    let texts = texts_by_id(&conn, id)
        .map_err(|e| e.to_string())?
        .ok_or("not_found")?;
    clear_edit(&conn, &texts.file_name).map_err(|e| e.to_string())?;
    super::learning::forget(&texts.file_name);
    Ok(())
}

/// Handy 删掉了的历史，SPEXT 这几张表里对应的行也删掉（录音期限清理时顺手做）。
pub(crate) fn prune_orphans(conn: &Connection) -> rusqlite::Result<usize> {
    let mut n = 0;
    for table in [
        "spext_entry_modes",
        "spext_entry_corrections",
        "spext_entry_asr",
        "spext_entry_edits",
        "spext_entry_translations",
    ] {
        n += conn.execute(
            &format!(
                "DELETE FROM {table} WHERE file_name NOT IN (SELECT file_name FROM transcription_history)"
            ),
            [],
        )?;
    }
    Ok(n)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// 和 Handy 迁移后的历史表一样的列，加上 SPEXT 的表。
    pub(crate) fn test_db() -> (std::path::PathBuf, Connection) {
        let dir = std::env::temp_dir().join(format!("spext-entries-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir_all(dir.join("recordings")).unwrap();
        let db = dir.join("history.db");
        {
            let conn = Connection::open(&db).unwrap();
            conn.execute_batch(
                "CREATE TABLE transcription_history (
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
                );",
            )
            .unwrap();
        }
        let conn = super::super::history::open_at(&db).unwrap();
        (dir, conn)
    }

    pub(crate) fn insert(conn: &Connection, ts: i64, raw: &str, out: Option<&str>) -> String {
        let file = format!("handy-{ts}.wav");
        conn.execute(
            "INSERT INTO transcription_history (file_name, timestamp, title, transcription_text, post_processed_text)
             VALUES (?1, ?2, 't', ?3, ?4)",
            params![file, ts, raw, out],
        )
        .unwrap();
        file
    }

    #[test]
    fn pages_search_and_filters() {
        let (dir, conn) = test_db();
        let a = insert(&conn, 100, "把这个会画存一下", Some("把这个会话存一下。"));
        let b = insert(&conn, 200, "明天开会", None);
        let c = insert(&conn, 300, "100% 的覆盖率_test", None);
        std::fs::write(dir.join("recordings").join(&b), b"").unwrap();
        conn.execute(
            "INSERT INTO spext_entry_modes (file_name, mode_id, mode_name) VALUES (?1, 'correct', '听写并校正')",
            [&a],
        )
        .unwrap();
        let rec = dir.join("recordings");
        let all = HistoryFilter::default();

        // 没筛选：按 id 倒序分页，不数总数
        let p = page_in(&conn, &rec, None, 2, &all).unwrap();
        assert_eq!(
            p.entries.iter().map(|e| e.timestamp).collect::<Vec<_>>(),
            vec![300, 200]
        );
        assert!(p.has_more && p.total.is_none());
        assert_eq!(
            p.extras.iter().map(|x| x.audio).collect::<Vec<_>>(),
            vec![false, true]
        );
        let p2 = page_in(&conn, &rec, Some(p.entries[1].id), 2, &all).unwrap();
        assert_eq!(p2.entries.len(), 1);
        assert!(!p2.has_more);

        // 搜索：原文、输出、改后都找；% 和 _ 按字面
        let f = |q: &str| HistoryFilter {
            query: Some(q.into()),
            ..Default::default()
        };
        assert_eq!(
            page_in(&conn, &rec, None, 30, &f("会话")).unwrap().total,
            Some(1)
        );
        assert_eq!(
            page_in(&conn, &rec, None, 30, &f("会画")).unwrap().total,
            Some(1)
        );
        assert_eq!(
            page_in(&conn, &rec, None, 30, &f("100%")).unwrap().total,
            Some(1)
        );
        assert_eq!(
            page_in(&conn, &rec, None, 30, &f("0%_")).unwrap().total,
            Some(0)
        );
        assert_eq!(
            page_in(&conn, &rec, None, 30, &f("_TEST")).unwrap().total,
            Some(1)
        );
        write_edit(&conn, &b, "明天下午开会", SOURCE_HISTORY).unwrap();
        let p = page_in(&conn, &rec, None, 30, &f("下午")).unwrap();
        assert_eq!(p.extras[0].edited_text.as_deref(), Some("明天下午开会"));

        // 日期、模式、只看改过的
        let range = HistoryFilter {
            from: Some(150),
            to: Some(300),
            ..Default::default()
        };
        assert_eq!(
            page_in(&conn, &rec, None, 30, &range).unwrap().total,
            Some(1)
        );
        let mode = HistoryFilter {
            mode_id: Some("correct".into()),
            ..Default::default()
        };
        assert_eq!(
            page_in(&conn, &rec, None, 30, &mode).unwrap().entries[0].file_name,
            a
        );
        let edited = HistoryFilter {
            edited_only: true,
            ..Default::default()
        };
        assert_eq!(
            page_in(&conn, &rec, None, 30, &edited).unwrap().total,
            Some(1)
        );
        clear_edit(&conn, &b).unwrap();
        assert_eq!(
            page_in(&conn, &rec, None, 30, &edited).unwrap().total,
            Some(0)
        );

        // 三份文本
        let t = texts_by_file(&conn, &a).unwrap().unwrap();
        assert_eq!(
            (t.rules.as_str(), t.output.as_str()),
            ("把这个会画存一下", "把这个会话存一下。")
        );
        let t = texts_by_file(&conn, &b).unwrap().unwrap();
        assert_eq!(t.output, "明天开会");

        // Handy 删了历史：SPEXT 的行也清掉
        conn.execute(
            "DELETE FROM transcription_history WHERE file_name = ?1",
            [&a],
        )
        .unwrap();
        assert_eq!(prune_orphans(&conn).unwrap(), 1);
        let _ = c;
        drop(conn);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 几万条时一页的查询时间（`cargo test --release history_page_speed -- --ignored --nocapture`）。
    #[test]
    #[ignore]
    fn history_page_speed() {
        let (dir, conn) = test_db();
        let n = 50_000;
        let tx = conn.unchecked_transaction().unwrap();
        for i in 0..n {
            let file = format!("handy-{i}.wav");
            tx.execute(
                "INSERT INTO transcription_history (file_name, timestamp, title, transcription_text, post_processed_text)
                 VALUES (?1, ?2, 't', ?3, ?4)",
                params![
                    file,
                    1_700_000_000 + i * 60,
                    format!("第 {i} 条：今天下午把新版本部署到测试环境，顺便看一下 GPU 服务器的显存"),
                    format!("第 {i} 条：今天下午把新版本部署到测试环境，顺便看一下 GPU 服务器的显存。")
                ],
            )
            .unwrap();
            if i % 3 == 0 {
                tx.execute(
                    "INSERT INTO spext_entry_modes (file_name, mode_id, mode_name) VALUES (?1, 'correct', 'x')",
                    [&file],
                )
                .unwrap();
            }
        }
        tx.commit().unwrap();
        let rec = dir.join("recordings");
        let time = |label: &str, f: &HistoryFilter, cursor: Option<i64>| {
            let t = std::time::Instant::now();
            let p = page_in(&conn, &rec, cursor, 30, f).unwrap();
            println!(
                "{label}: {:?}（{} 条，共 {:?}）",
                t.elapsed(),
                p.entries.len(),
                p.total
            );
        };
        time("第一页", &HistoryFilter::default(), None);
        time("翻到中间", &HistoryFilter::default(), Some(25_000));
        let q = |s: &str| HistoryFilter {
            query: Some(s.into()),
            ..Default::default()
        };
        time("搜常见词", &q("显存"), None);
        time("搜不存在的词", &q("没有这个词"), None);
        time("搜某一条", &q("第 49 条"), None);
        time(
            "最近 7 天",
            &HistoryFilter {
                from: Some(1_700_000_000 + (n - 7 * 24 * 60) * 60),
                ..Default::default()
            },
            None,
        );
        time(
            "按模式",
            &HistoryFilter {
                mode_id: Some("correct".into()),
                ..Default::default()
            },
            None,
        );
        let size = std::fs::metadata(dir.join("history.db")).unwrap().len();
        println!("数据库 {n} 条：{:.1} MB", size as f64 / 1e6);
        drop(conn);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
