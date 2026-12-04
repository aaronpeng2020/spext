//! `spext.db`：个人词库（spext-core 的 `lexicon::store`）和被接受的联想。
//!
//! 集合和主键：
//! - `term`：`term_key`（写法归一后的词）。两台设备各自加了同一个词时自然合成一条。
//! - `term_usage`：`term_key` ␟ 设备。每台设备只写自己那行，读的时候求和。
//! - `pair`：`wrong_key` ␟ `right_key`。
//! - `pair_count`：`wrong_key` ␟ `right_key` ␟ 设备（次数和否定次数）。
//! - `pair_example`：样例的 UUIDv7，记录里带改正对的自然键。
//! - `accepted`：被接受的联想的 UUIDv7，只增不改；本机清除不传播（要传播调 [`crate::hooks::accepted_cleared`]）。
//!
//! 词条、改正对、样例的删除本来就是删除标记（`deleted = 1`），作为记录内容同步（带着词本身，
//! 别的设备没有这个词时也能留下删除标记，「删过的词不再从历史统计里加回来」在各端都成立）。
//! `learn_events`、`history_terms` 不同步（见 docs/m5.md）。

use super::{
    join_key, mark_sql, split_key, Adapter, Applied, ApplyEffects, Loaded, Result, SEP,
    WHEN_ACTIVE, WHEN_LOCAL,
};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};

/// 触发器的版本（见 [`crate::local::install`]）。改了 [`Adapter::triggers`] 就加一。
pub const TRIGGERS_VERSION: u32 = 1;

pub const TERM: &str = "term";
pub const TERM_USAGE: &str = "term_usage";
pub const PAIR: &str = "pair";
pub const PAIR_COUNT: &str = "pair_count";
pub const PAIR_EXAMPLE: &str = "pair_example";
pub const ACCEPTED: &str = "accepted";

pub struct LexiconAdapter;

const SEP_SQL: &str = "char(31)";

fn pair_key_sql(row: &str) -> String {
    format!("{row}.wrong_key || {SEP_SQL} || {row}.right_key")
}

fn new_id() -> String {
    uuid::Uuid::now_v7().to_string()
}

fn term_id(conn: &Connection, key: &str) -> Result<Option<String>> {
    conn.prepare_cached("SELECT id FROM lexicon WHERE term_key = ?1")?
        .query_row([key], |r| r.get(0))
        .optional()
}

fn pair_id(conn: &Connection, wrong: &str, right: &str) -> Result<Option<String>> {
    conn.prepare_cached("SELECT id FROM corrections WHERE wrong_key = ?1 AND right_key = ?2")?
        .query_row([wrong, right], |r| r.get(0))
        .optional()
}

fn s<'a>(b: &'a Value, k: &str) -> &'a str {
    b.get(k).and_then(Value::as_str).unwrap_or("")
}

fn i(b: &Value, k: &str) -> i64 {
    b.get(k).and_then(Value::as_i64).unwrap_or(0)
}

fn flag(b: &Value, k: &str) -> bool {
    b.get(k).and_then(Value::as_bool).unwrap_or(false)
}

impl LexiconAdapter {
    fn load_term(conn: &Connection, key: &str) -> Result<Loaded> {
        let row = conn
            .prepare_cached(
                "SELECT term, pinyin, weight, source, created_at, updated_at, deleted FROM lexicon WHERE term_key = ?1",
            )?
            .query_row([key], |r| {
                Ok(json!({
                    "term": r.get::<_, String>(0)?,
                    "pinyin": r.get::<_, String>(1)?,
                    "weight": r.get::<_, f64>(2)?,
                    "source": r.get::<_, String>(3)?,
                    "created_at": r.get::<_, i64>(4)?,
                    "updated_at": r.get::<_, i64>(5)?,
                    "deleted": r.get::<_, i64>(6)? != 0,
                }))
            })
            .optional()?;
        Ok(row.map(Loaded::Live).unwrap_or(Loaded::Tomb))
    }

    fn load_usage(conn: &Connection, key: &str) -> Result<Loaded> {
        let parts = split_key(key);
        let [term, device] = parts[..] else {
            return Ok(Loaded::Forget);
        };
        let row = conn
            .prepare_cached(
                "SELECT u.uses, u.last_used_at, u.updated_at FROM lexicon_usage u JOIN lexicon l ON l.id = u.term_id
                 WHERE l.term_key = ?1 AND u.device_id = ?2",
            )?
            .query_row([term, device], |r| {
                Ok(json!({
                    "uses": r.get::<_, i64>(0)?,
                    "last_used_at": r.get::<_, Option<i64>>(1)?,
                    "updated_at": r.get::<_, i64>(2)?,
                }))
            })
            .optional()?;
        Ok(row.map(Loaded::Live).unwrap_or(Loaded::Tomb))
    }

    fn load_pair(conn: &Connection, key: &str) -> Result<Loaded> {
        let parts = split_key(key);
        let [w, r] = parts[..] else {
            return Ok(Loaded::Forget);
        };
        let row = conn
            .prepare_cached(
                "SELECT wrong, right, pinyin_key, source, confirmed, disabled, created_at, updated_at, deleted
                 FROM corrections WHERE wrong_key = ?1 AND right_key = ?2",
            )?
            .query_row([w, r], |r| {
                Ok(json!({
                    "wrong": r.get::<_, String>(0)?,
                    "right": r.get::<_, String>(1)?,
                    "pinyin_key": r.get::<_, String>(2)?,
                    "source": r.get::<_, String>(3)?,
                    "confirmed": r.get::<_, i64>(4)? != 0,
                    "disabled": r.get::<_, i64>(5)? != 0,
                    "created_at": r.get::<_, i64>(6)?,
                    "updated_at": r.get::<_, i64>(7)?,
                    "deleted": r.get::<_, i64>(8)? != 0,
                }))
            })
            .optional()?;
        Ok(row.map(Loaded::Live).unwrap_or(Loaded::Tomb))
    }

    fn load_count(conn: &Connection, key: &str) -> Result<Loaded> {
        let parts = split_key(key);
        let [w, r, device] = parts[..] else {
            return Ok(Loaded::Forget);
        };
        let row = conn
            .prepare_cached(
                "SELECT n.count, n.rejected, n.updated_at FROM correction_counts n JOIN corrections c ON c.id = n.pair_id
                 WHERE c.wrong_key = ?1 AND c.right_key = ?2 AND n.device_id = ?3",
            )?
            .query_row([w, r, device], |r| {
                Ok(json!({
                    "count": r.get::<_, i64>(0)?,
                    "rejected": r.get::<_, i64>(1)?,
                    "updated_at": r.get::<_, i64>(2)?,
                }))
            })
            .optional()?;
        Ok(row.map(Loaded::Live).unwrap_or(Loaded::Tomb))
    }

    fn load_example(conn: &Connection, key: &str) -> Result<Loaded> {
        let row = conn
            .prepare_cached(
                "SELECT c.wrong_key, c.right_key, e.context, e.negative, e.created_at, e.updated_at, e.deleted
                 FROM correction_examples e JOIN corrections c ON c.id = e.pair_id WHERE e.id = ?1",
            )?
            .query_row([key], |r| {
                Ok(json!({
                    "pair": join_key(&[&r.get::<_, String>(0)?, &r.get::<_, String>(1)?]),
                    "context": r.get::<_, String>(2)?,
                    "negative": r.get::<_, i64>(3)? != 0,
                    "created_at": r.get::<_, i64>(4)?,
                    "updated_at": r.get::<_, i64>(5)?,
                    "deleted": r.get::<_, i64>(6)? != 0,
                }))
            })
            .optional()?;
        Ok(row.map(Loaded::Live).unwrap_or(Loaded::Tomb))
    }

    fn load_accepted(conn: &Connection, key: &str) -> Result<Loaded> {
        let row = conn
            .prepare_cached(
                "SELECT text, app, created_at FROM autocomplete_accepted WHERE id = ?1",
            )?
            .query_row([key], |r| {
                Ok(json!({
                    "text": r.get::<_, String>(0)?,
                    "app": r.get::<_, String>(1)?,
                    "created_at": r.get::<_, i64>(2)?,
                }))
            })
            .optional()?;
        Ok(row.map(Loaded::Live).unwrap_or(Loaded::Forget))
    }

    fn apply_term(conn: &Connection, key: &str, body: Option<&Value>) -> Result<Applied> {
        let Some(b) = body else {
            conn.execute("UPDATE lexicon SET deleted = 1 WHERE term_key = ?1", [key])?;
            return Ok(Applied::Done);
        };
        let updated = i(b, "updated_at");
        let changed = conn.execute(
            "UPDATE lexicon SET term = ?2, pinyin = ?3, weight = ?4, source = ?5,
                created_at = MIN(created_at, ?6), updated_at = ?7, deleted = ?8 WHERE term_key = ?1",
            params![
                key,
                s(b, "term"),
                s(b, "pinyin"),
                b.get("weight").and_then(Value::as_f64).unwrap_or(1.0),
                s(b, "source"),
                i(b, "created_at"),
                updated,
                flag(b, "deleted")
            ],
        )?;
        if changed == 0 {
            conn.execute(
                "INSERT INTO lexicon (id, term, term_key, pinyin, weight, source, created_at, updated_at, deleted)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![
                    new_id(),
                    s(b, "term"),
                    key,
                    s(b, "pinyin"),
                    b.get("weight").and_then(Value::as_f64).unwrap_or(1.0),
                    s(b, "source"),
                    i(b, "created_at"),
                    updated,
                    flag(b, "deleted")
                ],
            )?;
        }
        Ok(Applied::Done)
    }

    fn apply_usage(conn: &Connection, key: &str, body: Option<&Value>) -> Result<Applied> {
        let parts = split_key(key);
        let [term, device] = parts[..] else {
            return Ok(Applied::Skip);
        };
        let Some(tid) = term_id(conn, term)? else {
            return Ok(
                if body.is_some() && !super::parent_gone(conn, TERM, term)? {
                    Applied::Defer
                } else {
                    Applied::Skip
                },
            );
        };
        let Some(b) = body else {
            conn.execute(
                "DELETE FROM lexicon_usage WHERE term_id = ?1 AND device_id = ?2",
                params![tid, device],
            )?;
            return Ok(Applied::Done);
        };
        conn.execute(
            "INSERT INTO lexicon_usage (term_id, device_id, uses, last_used_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(term_id, device_id) DO UPDATE SET uses = excluded.uses,
                last_used_at = excluded.last_used_at, updated_at = excluded.updated_at",
            params![
                tid,
                device,
                i(b, "uses"),
                b.get("last_used_at").and_then(Value::as_i64),
                i(b, "updated_at")
            ],
        )?;
        Ok(Applied::Done)
    }

    fn apply_pair(conn: &Connection, key: &str, body: Option<&Value>) -> Result<Applied> {
        let parts = split_key(key);
        let [wk, rk] = parts[..] else {
            return Ok(Applied::Skip);
        };
        let Some(b) = body else {
            conn.execute(
                "UPDATE corrections SET deleted = 1 WHERE wrong_key = ?1 AND right_key = ?2",
                [wk, rk],
            )?;
            return Ok(Applied::Done);
        };
        let changed = conn.execute(
            "UPDATE corrections SET wrong = ?3, right = ?4, pinyin_key = ?5, source = ?6, confirmed = ?7,
                disabled = ?8, created_at = MIN(created_at, ?9), updated_at = ?10, deleted = ?11
             WHERE wrong_key = ?1 AND right_key = ?2",
            params![
                wk,
                rk,
                s(b, "wrong"),
                s(b, "right"),
                s(b, "pinyin_key"),
                s(b, "source"),
                flag(b, "confirmed"),
                flag(b, "disabled"),
                i(b, "created_at"),
                i(b, "updated_at"),
                flag(b, "deleted")
            ],
        )?;
        if changed == 0 {
            conn.execute(
                "INSERT INTO corrections (id, wrong, right, wrong_key, right_key, pinyin_key, source, confirmed,
                    disabled, created_at, updated_at, deleted)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
                params![
                    new_id(),
                    s(b, "wrong"),
                    s(b, "right"),
                    wk,
                    rk,
                    s(b, "pinyin_key"),
                    s(b, "source"),
                    flag(b, "confirmed"),
                    flag(b, "disabled"),
                    i(b, "created_at"),
                    i(b, "updated_at"),
                    flag(b, "deleted")
                ],
            )?;
        }
        Ok(Applied::Done)
    }

    fn apply_count(conn: &Connection, key: &str, body: Option<&Value>) -> Result<Applied> {
        let parts = split_key(key);
        let [wk, rk, device] = parts[..] else {
            return Ok(Applied::Skip);
        };
        let Some(pid) = pair_id(conn, wk, rk)? else {
            return Ok(
                if body.is_some() && !super::parent_gone(conn, PAIR, &join_key(&[wk, rk]))? {
                    Applied::Defer
                } else {
                    Applied::Skip
                },
            );
        };
        let Some(b) = body else {
            conn.execute(
                "DELETE FROM correction_counts WHERE pair_id = ?1 AND device_id = ?2",
                params![pid, device],
            )?;
            return Ok(Applied::Done);
        };
        conn.execute(
            "INSERT INTO correction_counts (pair_id, device_id, count, rejected, updated_at) VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(pair_id, device_id) DO UPDATE SET count = excluded.count, rejected = excluded.rejected,
                updated_at = excluded.updated_at",
            params![pid, device, i(b, "count"), i(b, "rejected"), i(b, "updated_at")],
        )?;
        Ok(Applied::Done)
    }

    fn apply_example(conn: &Connection, key: &str, body: Option<&Value>) -> Result<Applied> {
        let Some(b) = body else {
            conn.execute(
                "UPDATE correction_examples SET deleted = 1 WHERE id = ?1",
                [key],
            )?;
            return Ok(Applied::Done);
        };
        let pair = s(b, "pair");
        let parts = split_key(pair);
        let [wk, rk] = parts[..] else {
            return Ok(Applied::Skip);
        };
        let Some(pid) = pair_id(conn, wk, rk)? else {
            return Ok(if super::parent_gone(conn, PAIR, pair)? {
                Applied::Skip
            } else {
                Applied::Defer
            });
        };
        conn.execute(
            "INSERT INTO correction_examples (id, pair_id, context, created_at, updated_at, deleted, negative)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(id) DO UPDATE SET pair_id = excluded.pair_id, context = excluded.context,
                updated_at = excluded.updated_at, deleted = excluded.deleted, negative = excluded.negative",
            params![
                key,
                pid,
                s(b, "context"),
                i(b, "created_at"),
                i(b, "updated_at"),
                flag(b, "deleted"),
                flag(b, "negative")
            ],
        )?;
        Ok(Applied::Done)
    }

    fn apply_accepted(conn: &Connection, key: &str, body: Option<&Value>) -> Result<Applied> {
        match body {
            None => {
                conn.execute("DELETE FROM autocomplete_accepted WHERE id = ?1", [key])?;
            }
            Some(b) => {
                conn.execute(
                    "INSERT OR IGNORE INTO autocomplete_accepted (id, text, app, created_at) VALUES (?1, ?2, ?3, ?4)",
                    params![key, s(b, "text"), s(b, "app"), i(b, "created_at")],
                )?;
            }
        }
        Ok(Applied::Done)
    }
}

impl Adapter for LexiconAdapter {
    fn name(&self) -> &'static str {
        "lexicon"
    }

    fn collections(&self) -> &'static [&'static str] {
        &[TERM, TERM_USAGE, PAIR, PAIR_COUNT, PAIR_EXAMPLE, ACCEPTED]
    }

    fn install(&self, conn: &Connection) -> Result<()> {
        // 表由 spext-core 的 Store 建（迁移 1～3）
        let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if version < 3 {
            return Err(rusqlite::Error::InvalidColumnName(format!(
                "spext.db schema version {version} < 3 (open it with spext_core::lexicon::Store first)"
            )));
        }
        Ok(())
    }

    fn triggers_version(&self) -> u32 {
        TRIGGERS_VERSION
    }

    fn reconcile(&self, conn: &Connection) -> Result<()> {
        // 触发器不在时清掉的被接受的联想：照 `spext_sync_accepted_del` 记成本机忘掉
        conn.execute(
            "UPDATE spext_sync_rows SET gone = 1 WHERE coll = ?1 AND deleted = 0
               AND key NOT IN (SELECT id FROM autocomplete_accepted)",
            [ACCEPTED],
        )?;
        Ok(())
    }

    fn triggers(&self) -> String {
        let sep = SEP_SQL;
        let term_k = "SELECT NEW.term_key AS k";
        let old_term_k = "SELECT OLD.term_key AS k WHERE OLD.term_key != NEW.term_key";
        let usage_of_new = format!(
            "SELECT NEW.term_key || {sep} || device_id AS k FROM lexicon_usage WHERE term_id = NEW.id AND OLD.term_key != NEW.term_key"
        );
        let usage_k = format!(
            "SELECT (SELECT term_key FROM lexicon WHERE id = NEW.term_id) || {sep} || NEW.device_id AS k"
        );
        let pair_k = format!("SELECT {} AS k", pair_key_sql("NEW"));
        let old_pair_k = format!(
            "SELECT {} AS k WHERE OLD.wrong_key != NEW.wrong_key OR OLD.right_key != NEW.right_key",
            pair_key_sql("OLD")
        );
        let counts_of_new = format!(
            "SELECT {} || {sep} || device_id AS k FROM correction_counts WHERE pair_id = NEW.id
               AND (OLD.wrong_key != NEW.wrong_key OR OLD.right_key != NEW.right_key)",
            pair_key_sql("NEW")
        );
        let examples_of_new = "SELECT id AS k FROM correction_examples WHERE pair_id = NEW.id
               AND (OLD.wrong_key != NEW.wrong_key OR OLD.right_key != NEW.right_key)";
        let count_k = format!(
            "SELECT (SELECT wrong_key || {sep} || right_key FROM corrections WHERE id = NEW.pair_id) || {sep} || NEW.device_id AS k"
        );
        let triggers = [
            ("lexicon_ins", "INSERT", "lexicon", mark_sql(TERM, term_k)),
            (
                "lexicon_upd",
                "UPDATE",
                "lexicon",
                format!(
                    "{} {} {}",
                    mark_sql(TERM, term_k),
                    mark_sql(TERM, old_term_k),
                    mark_sql(TERM_USAGE, &usage_of_new)
                ),
            ),
            (
                "usage_ins",
                "INSERT",
                "lexicon_usage",
                mark_sql(TERM_USAGE, &usage_k),
            ),
            (
                "usage_upd",
                "UPDATE",
                "lexicon_usage",
                mark_sql(TERM_USAGE, &usage_k),
            ),
            (
                "pairs_ins",
                "INSERT",
                "corrections",
                mark_sql(PAIR, &pair_k),
            ),
            (
                "pairs_upd",
                "UPDATE",
                "corrections",
                format!(
                    "{} {} {} {}",
                    mark_sql(PAIR, &pair_k),
                    mark_sql(PAIR, &old_pair_k),
                    mark_sql(PAIR_COUNT, &counts_of_new),
                    mark_sql(PAIR_EXAMPLE, examples_of_new)
                ),
            ),
            (
                "counts_ins",
                "INSERT",
                "correction_counts",
                mark_sql(PAIR_COUNT, &count_k),
            ),
            (
                "counts_upd",
                "UPDATE",
                "correction_counts",
                mark_sql(PAIR_COUNT, &count_k),
            ),
            (
                "examples_ins",
                "INSERT",
                "correction_examples",
                mark_sql(PAIR_EXAMPLE, "SELECT NEW.id AS k"),
            ),
            (
                "examples_upd",
                "UPDATE",
                "correction_examples",
                mark_sql(PAIR_EXAMPLE, "SELECT NEW.id AS k"),
            ),
            (
                "accepted_ins",
                "INSERT",
                "autocomplete_accepted",
                mark_sql(ACCEPTED, "SELECT NEW.id AS k"),
            ),
        ];
        let mut sql = String::new();
        for (name, event, table, body) in triggers {
            sql.push_str(&format!(
                "CREATE TRIGGER spext_sync_{name} AFTER {event} ON {table} {WHEN_ACTIVE} BEGIN {body} END;\n"
            ));
        }
        // 清除被接受的联想 = 本机忘掉
        sql.push_str(&format!(
            "CREATE TRIGGER spext_sync_accepted_del AFTER DELETE ON autocomplete_accepted {WHEN_LOCAL}
             BEGIN
               UPDATE spext_sync_rows SET gone = 1 WHERE coll = '{ACCEPTED}' AND key = OLD.id AND deleted = 0;
               DELETE FROM spext_sync_dirty WHERE coll = '{ACCEPTED}' AND key = OLD.id AND tomb = 0;
             END;\n"
        ));
        sql
    }

    fn enroll(&self, conn: &Connection) -> Result<()> {
        let sep = SEP;
        let not_synced = |coll: &str, key: &str| {
            format!("NOT EXISTS (SELECT 1 FROM spext_sync_rows r WHERE r.coll = '{coll}' AND r.key = {key})")
        };
        let statements = [
            (
                TERM,
                "l.term_key".to_string(),
                "l.updated_at",
                "lexicon l".to_string(),
            ),
            (
                TERM_USAGE,
                format!("l.term_key || char({}) || u.device_id", sep as u32),
                "u.updated_at",
                "lexicon_usage u JOIN lexicon l ON l.id = u.term_id".to_string(),
            ),
            (
                PAIR,
                pair_key_sql("c"),
                "c.updated_at",
                "corrections c".to_string(),
            ),
            (
                PAIR_COUNT,
                format!("{} || char(31) || n.device_id", pair_key_sql("c")),
                "n.updated_at",
                "correction_counts n JOIN corrections c ON c.id = n.pair_id".to_string(),
            ),
            (
                PAIR_EXAMPLE,
                "e.id".to_string(),
                "e.updated_at",
                "correction_examples e JOIN corrections c ON c.id = e.pair_id".to_string(),
            ),
            (
                ACCEPTED,
                "a.id".to_string(),
                "a.created_at",
                "autocomplete_accepted a".to_string(),
            ),
        ];
        for (coll, key, ver, from) in statements {
            conn.execute(
                &format!(
                    "INSERT INTO spext_sync_dirty (coll, key, ver)
                     SELECT '{coll}', {key}, {} FROM {from} WHERE {}
                     ON CONFLICT(coll, key) DO NOTHING",
                    // 更新时间是远端也能写进来的值：夹住再乘，免得溢出
                    super::ver_of_ms_sql(&format!("MAX({ver}, 1)")),
                    not_synced(coll, &key)
                ),
                [],
            )?;
        }
        Ok(())
    }

    fn load(&self, conn: &Connection, coll: &str, key: &str) -> Result<Loaded> {
        match coll {
            TERM => Self::load_term(conn, key),
            TERM_USAGE => Self::load_usage(conn, key),
            PAIR => Self::load_pair(conn, key),
            PAIR_COUNT => Self::load_count(conn, key),
            PAIR_EXAMPLE => Self::load_example(conn, key),
            ACCEPTED => Self::load_accepted(conn, key),
            _ => Ok(Loaded::Forget),
        }
    }

    fn apply(
        &self,
        conn: &Connection,
        coll: &str,
        key: &str,
        body: Option<&Value>,
        _fx: &mut ApplyEffects,
    ) -> Result<Applied> {
        match coll {
            TERM => Self::apply_term(conn, key, body),
            TERM_USAGE => Self::apply_usage(conn, key, body),
            PAIR => Self::apply_pair(conn, key, body),
            PAIR_COUNT => Self::apply_count(conn, key, body),
            PAIR_EXAMPLE => Self::apply_example(conn, key, body),
            ACCEPTED => Self::apply_accepted(conn, key, body),
            _ => Ok(Applied::Skip),
        }
    }
}
