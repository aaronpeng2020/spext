//! 服务端的存储：SQLite，每个同步空间的设备和记录。只存密文、记录 id、版本、设备 id、删除标记和序号。

use rusqlite::{params, Connection, OptionalExtension, Transaction};
use std::path::Path;

const SCHEMA: &str = "
PRAGMA journal_mode = WAL;
PRAGMA synchronous = NORMAL;
-- 删掉、覆盖的密文用零覆盖，不留在空闲页里（关闭空间、更新记录后旧版本的密文）
PRAGMA secure_delete = ON;
-- 检查点之后把 WAL 截到这么大：WAL 里旧的帧（含旧密文）不会一直留在文件里
PRAGMA journal_size_limit = 4194304;
CREATE TABLE IF NOT EXISTS spaces (
    id TEXT PRIMARY KEY,
    auth_hash BLOB NOT NULL,
    created_at INTEGER NOT NULL,
    closed INTEGER NOT NULL DEFAULT 0,
    closed_at INTEGER NOT NULL DEFAULT 0,
    head INTEGER NOT NULL DEFAULT 0,
    bytes INTEGER NOT NULL DEFAULT 0,
    records INTEGER NOT NULL DEFAULT 0,
    tombstones INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS devices (
    space TEXT NOT NULL,
    id TEXT NOT NULL,
    info BLOB NOT NULL,
    created_at INTEGER NOT NULL,
    last_seen INTEGER NOT NULL,
    revoked INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (space, id)
);
CREATE TABLE IF NOT EXISTS records (
    space TEXT NOT NULL,
    rid TEXT NOT NULL,
    seq INTEGER NOT NULL,
    ver INTEGER NOT NULL,
    device TEXT NOT NULL,
    deleted INTEGER NOT NULL,
    blob BLOB NOT NULL,
    PRIMARY KEY (space, rid)
);
CREATE UNIQUE INDEX IF NOT EXISTS records_seq ON records (space, seq);
";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Space {
    pub id: String,
    pub auth_hash: Vec<u8>,
    pub closed: bool,
    pub head: u64,
    pub bytes: u64,
    pub records: u64,
    pub tombstones: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Device {
    pub id: String,
    pub info: Vec<u8>,
    pub created_at: i64,
    pub last_seen: i64,
    pub revoked: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    pub seq: u64,
    pub rid: String,
    pub ver: u64,
    pub device: String,
    pub deleted: bool,
    pub blob: Vec<u8>,
}

/// 推送一条的结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PutResult {
    Stored(u64),
    Duplicate(u64),
    Stale(u64),
}

pub struct Store {
    pub conn: Connection,
}

impl Store {
    pub fn open(path: &Path) -> rusqlite::Result<Self> {
        let conn = Connection::open(path)?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        conn.execute_batch(SCHEMA)?;
        Ok(Self { conn })
    }

    pub fn open_in_memory() -> rusqlite::Result<Self> {
        let conn = Connection::open_in_memory()?;
        conn.execute_batch(SCHEMA)?;
        Ok(Self { conn })
    }

    pub fn space(conn: &Connection, id: &str) -> rusqlite::Result<Option<Space>> {
        conn.prepare_cached(
            "SELECT id, auth_hash, closed, head, bytes, records, tombstones FROM spaces WHERE id = ?1",
        )?
        .query_row([id], |r| {
            Ok(Space {
                id: r.get(0)?,
                auth_hash: r.get(1)?,
                closed: r.get::<_, i64>(2)? != 0,
                head: r.get::<_, i64>(3)? as u64,
                bytes: r.get::<_, i64>(4)? as u64,
                records: r.get::<_, i64>(5)? as u64,
                tombstones: r.get::<_, i64>(6)? as u64,
            })
        })
        .optional()
    }

    pub fn count_open_spaces(conn: &Connection) -> rusqlite::Result<u64> {
        conn.query_row("SELECT COUNT(*) FROM spaces WHERE closed = 0", [], |r| {
            r.get::<_, i64>(0)
        })
        .map(|v| v as u64)
    }

    pub fn count_closed_spaces(conn: &Connection) -> rusqlite::Result<u64> {
        conn.query_row("SELECT COUNT(*) FROM spaces WHERE closed = 1", [], |r| {
            r.get::<_, i64>(0)
        })
        .map(|v| v as u64)
    }

    /// 已关闭的空间只留最近关闭的 `keep` 个（更早的连那一行一起删掉）。被删掉的空间，拿着它旧密钥的设备
    /// 再来时会新建一个空的同步空间（只有它自己，数据照样是密文），而不是收到 410。
    pub fn purge_closed(conn: &Connection, keep: u64) -> rusqlite::Result<usize> {
        conn.execute(
            "DELETE FROM spaces WHERE closed = 1 AND id NOT IN
               (SELECT id FROM spaces WHERE closed = 1 ORDER BY closed_at DESC, rowid DESC LIMIT ?1)",
            [keep.min(i64::MAX as u64) as i64],
        )
    }

    /// 没撤销的设备数（设备数上限只算这些）和全部设备数（含已撤销）。
    pub fn device_counts(conn: &Connection, space: &str) -> rusqlite::Result<(u32, u32)> {
        conn.query_row(
            "SELECT COALESCE(SUM(revoked = 0), 0), COUNT(*) FROM devices WHERE space = ?1",
            [space],
            |r| Ok((r.get::<_, i64>(0)? as u32, r.get::<_, i64>(1)? as u32)),
        )
    }

    /// 把 WAL 写回主库并截短（关闭空间之后调：被删掉的密文不在 WAL 里留着）。
    pub fn checkpoint(conn: &Connection) -> rusqlite::Result<()> {
        conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))
    }

    pub fn create_space(
        conn: &Connection,
        id: &str,
        auth_hash: &[u8],
        now: i64,
    ) -> rusqlite::Result<()> {
        conn.execute(
            "INSERT INTO spaces (id, auth_hash, created_at) VALUES (?1, ?2, ?3)",
            params![id, auth_hash, now],
        )?;
        Ok(())
    }

    pub fn device(conn: &Connection, space: &str, id: &str) -> rusqlite::Result<Option<Device>> {
        conn.prepare_cached(
            "SELECT id, info, created_at, last_seen, revoked FROM devices WHERE space = ?1 AND id = ?2",
        )?
        .query_row([space, id], |r| {
            Ok(Device {
                id: r.get(0)?,
                info: r.get(1)?,
                created_at: r.get(2)?,
                last_seen: r.get(3)?,
                revoked: r.get::<_, i64>(4)? != 0,
            })
        })
        .optional()
    }

    pub fn devices(conn: &Connection, space: &str) -> rusqlite::Result<Vec<Device>> {
        conn.prepare_cached(
            "SELECT id, info, created_at, last_seen, revoked FROM devices WHERE space = ?1 ORDER BY created_at, id",
        )?
        .query_map([space], |r| {
            Ok(Device {
                id: r.get(0)?,
                info: r.get(1)?,
                created_at: r.get(2)?,
                last_seen: r.get(3)?,
                revoked: r.get::<_, i64>(4)? != 0,
            })
        })?
        .collect()
    }

    pub fn upsert_device(
        conn: &Connection,
        space: &str,
        id: &str,
        info: &[u8],
        now: i64,
    ) -> rusqlite::Result<()> {
        conn.execute(
            "INSERT INTO devices (space, id, info, created_at, last_seen) VALUES (?1, ?2, ?3, ?4, ?4)
             ON CONFLICT(space, id) DO UPDATE SET info = excluded.info, last_seen = excluded.last_seen",
            params![space, id, info, now],
        )?;
        Ok(())
    }

    pub fn touch_device(
        conn: &Connection,
        space: &str,
        id: &str,
        now: i64,
    ) -> rusqlite::Result<()> {
        // 一分钟内只写一次，免得每个请求都写盘
        conn.prepare_cached(
            "UPDATE devices SET last_seen = ?3 WHERE space = ?1 AND id = ?2 AND last_seen < ?3 - 60000",
        )?
        .execute(params![space, id, now])?;
        Ok(())
    }

    pub fn revoke_device(conn: &Connection, space: &str, id: &str) -> rusqlite::Result<bool> {
        Ok(conn.execute(
            "UPDATE devices SET revoked = 1 WHERE space = ?1 AND id = ?2",
            params![space, id],
        )? > 0)
    }

    /// 清空并关闭：删掉设备和记录，留着空间那一行（`closed = 1`）和凭证的哈希，以后用这把钥匙的请求都回 `space_closed`。
    pub fn close_space(conn: &Connection, space: &str, now: i64) -> rusqlite::Result<()> {
        conn.execute("DELETE FROM records WHERE space = ?1", [space])?;
        conn.execute("DELETE FROM devices WHERE space = ?1", [space])?;
        conn.execute(
            "UPDATE spaces SET closed = 1, closed_at = ?2, bytes = 0, records = 0, tombstones = 0 WHERE id = ?1",
            rusqlite::params![space, now],
        )?;
        Ok(())
    }

    /// 存一条（在调用方的事务里）。同一个 rid 只留 (ver, device) 最大的那份；更新就发新序号。
    /// 返回结果和存储的变化量（字节、条数、删除标记数）。
    pub fn put(
        tx: &Transaction,
        space: &str,
        rid: &str,
        ver: u64,
        device: &str,
        deleted: bool,
        blob: &[u8],
    ) -> rusqlite::Result<(PutResult, i64, i64, i64)> {
        let existing: Option<(u64, String, u64, i64, bool)> = tx
            .prepare_cached(
                "SELECT ver, device, seq, length(blob), deleted FROM records WHERE space = ?1 AND rid = ?2",
            )?
            .query_row([space, rid], |r| {
                Ok((
                    r.get::<_, i64>(0)? as u64,
                    r.get(1)?,
                    r.get::<_, i64>(2)? as u64,
                    r.get(3)?,
                    r.get::<_, i64>(4)? != 0,
                ))
            })
            .optional()?;
        if let Some((ev, ed, eseq, _, _)) = &existing {
            match (ver, device).cmp(&(*ev, ed.as_str())) {
                std::cmp::Ordering::Equal => return Ok((PutResult::Duplicate(*eseq), 0, 0, 0)),
                std::cmp::Ordering::Less => return Ok((PutResult::Stale(*eseq), 0, 0, 0)),
                std::cmp::Ordering::Greater => {}
            }
        }
        let seq: i64 = tx
            .prepare_cached("UPDATE spaces SET head = head + 1 WHERE id = ?1 RETURNING head")?
            .query_row([space], |r| r.get(0))?;
        tx.prepare_cached(
            "INSERT INTO records (space, rid, seq, ver, device, deleted, blob) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(space, rid) DO UPDATE SET seq = excluded.seq, ver = excluded.ver, device = excluded.device,
                deleted = excluded.deleted, blob = excluded.blob",
        )?
        .execute(params![space, rid, seq, ver as i64, device, deleted, blob])?;
        let (dbytes, drecords, dtomb) = match existing {
            Some((_, _, _, len, was_deleted)) => (
                blob.len() as i64 - len,
                0,
                deleted as i64 - was_deleted as i64,
            ),
            None => (blob.len() as i64, 1, deleted as i64),
        };
        Ok((PutResult::Stored(seq as u64), dbytes, drecords, dtomb))
    }

    pub fn add_usage(
        tx: &Transaction,
        space: &str,
        bytes: i64,
        records: i64,
        tombstones: i64,
    ) -> rusqlite::Result<()> {
        tx.prepare_cached(
            "UPDATE spaces SET bytes = bytes + ?2, records = records + ?3, tombstones = tombstones + ?4 WHERE id = ?1",
        )?
        .execute(params![space, bytes, records, tombstones])?;
        Ok(())
    }

    /// 序号大于 `after` 的，最多 `limit` 条，按序号排。第二个返回值：后面还有没有。
    pub fn pull(
        conn: &Connection,
        space: &str,
        after: u64,
        limit: u32,
    ) -> rusqlite::Result<(Vec<Record>, bool)> {
        let mut rows: Vec<Record> = conn
            .prepare_cached(
                "SELECT seq, rid, ver, device, deleted, blob FROM records WHERE space = ?1 AND seq > ?2
                 ORDER BY seq LIMIT ?3",
            )?
            .query_map(params![space, after.min(i64::MAX as u64) as i64, limit as i64 + 1], |r| {
                Ok(Record {
                    seq: r.get::<_, i64>(0)? as u64,
                    rid: r.get(1)?,
                    ver: r.get::<_, i64>(2)? as u64,
                    device: r.get(3)?,
                    deleted: r.get::<_, i64>(4)? != 0,
                    blob: r.get(5)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        let more = rows.len() > limit as usize;
        rows.truncate(limit as usize);
        Ok((rows, more))
    }
}
