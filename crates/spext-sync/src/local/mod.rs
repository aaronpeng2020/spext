//! 本地库的接入：在应用的 SQLite 库里加同步元数据表和触发器，读出本地改动、把远端的记录合并进来。
//!
//! 每个库里加三张表（都是 `spext_sync_` 开头，不改任何已有表的列）：
//!
//! - `spext_sync_ctl`：一行。`enabled` 同步开没开、`applying` 引擎正在写（触发器不记）、`hlc` 这个库的时钟、
//!   `fake_now` 测试里注入的时间、`space` 上次推到哪个同步空间。
//! - `spext_sync_dirty(coll, key, ver, tomb)`：本地改过、还没推上去的记录。触发器写，推送成功后删。
//!   `tomb = 1` 是显式的删除（用户删了一条历史），不管行还在不在都推删除标记。
//! - `spext_sync_rows(coll, key, ver, dev, deleted, gone)`：本地这份记录的版本（推上去的或合并进来的）。
//!   `gone = 1`：本机忘掉了（按保留期清理掉的历史），以后别的设备改了它也不拉回来。
//!
//! 各个库的表怎么读、怎么写在 [`history`] 和 [`lexicon`] 里，它们实现 [`Adapter`]。

pub mod history;
pub mod lexicon;

use crate::hlc;
use rusqlite::{params, Connection, OptionalExtension, Transaction, TransactionBehavior};
use serde_json::Value;
use std::path::Path;

/// 主键里多个部分之间的分隔符（U+001F）。
pub const SEP: char = '\u{1f}';

pub type Result<T> = std::result::Result<T, rusqlite::Error>;

const COMMON_SQL: &str = "
CREATE TABLE IF NOT EXISTS spext_sync_ctl (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    enabled INTEGER NOT NULL DEFAULT 0,
    applying INTEGER NOT NULL DEFAULT 0,
    hlc INTEGER NOT NULL DEFAULT 0,
    fake_now INTEGER,
    space TEXT NOT NULL DEFAULT '',
    triggers INTEGER NOT NULL DEFAULT 0
);
INSERT OR IGNORE INTO spext_sync_ctl (id) VALUES (1);
CREATE TABLE IF NOT EXISTS spext_sync_dirty (
    coll TEXT NOT NULL,
    key TEXT NOT NULL,
    ver INTEGER NOT NULL,
    tomb INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (coll, key)
);
CREATE INDEX IF NOT EXISTS spext_sync_dirty_ver ON spext_sync_dirty (ver);
CREATE TABLE IF NOT EXISTS spext_sync_rows (
    coll TEXT NOT NULL,
    key TEXT NOT NULL,
    ver INTEGER NOT NULL,
    dev TEXT NOT NULL,
    deleted INTEGER NOT NULL DEFAULT 0,
    gone INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (coll, key)
);
";

/// 触发器的条件：同步开着、不是引擎自己在写。
pub(crate) const WHEN_ACTIVE: &str =
    "WHEN (SELECT enabled = 1 AND applying = 0 FROM spext_sync_ctl WHERE id = 1)";
/// 删除类触发器的条件：不是引擎自己在写（同步关着时也要记下 gone）。
pub(crate) const WHEN_LOCAL: &str = "WHEN (SELECT applying = 0 FROM spext_sync_ctl WHERE id = 1)";

/// 现在的毫秒数（SQL 表达式，测试里用 `fake_now`）。
pub(crate) const NOW_MS_SQL: &str = "COALESCE((SELECT fake_now FROM spext_sync_ctl WHERE id = 1), \
     CAST((julianday('now') - 2440587.5) * 86400000.0 AS INTEGER))";

/// 版本号的上限（SQL 里用，见 [`hlc::MAX`]）。
pub(crate) const HLC_MAX_SQL: &str = "4611686018427387904";

/// 毫秒数（SQL 表达式，可能是远端写进来的任意值）转成版本号：先夹在 0 和上限之间再乘，免得整数溢出变成 REAL。
pub(crate) fn ver_of_ms_sql(ms: &str) -> String {
    format!("(MIN(MAX(CAST({ms} AS INTEGER), 0), 70368744177663) * 65536)")
}

/// 触发器里推时钟：`MIN(MAX(hlc + 1, 现在), 上限)`。饱和在上限，`hlc + 1` 不会溢出。
pub(crate) fn tick_sql() -> String {
    format!(
        "UPDATE spext_sync_ctl SET hlc = MIN(MAX(hlc + 1, {}), {HLC_MAX_SQL}) WHERE id = 1;",
        ver_of_ms_sql(&format!("({NOW_MS_SQL})"))
    )
}

/// 触发器里「把这些 key 标成脏」的语句。`keys` 是一个 `SELECT <表达式> AS k FROM ...` 子查询。
/// 不用 `INSERT OR REPLACE`：触发它的语句如果带了冲突子句（`INSERT OR IGNORE` 之类），会盖掉触发器里的。
pub(crate) fn mark_sql(coll: &str, keys: &str) -> String {
    format!(
        "{}
         UPDATE spext_sync_dirty SET ver = (SELECT hlc FROM spext_sync_ctl WHERE id = 1), tomb = 0
           WHERE coll = '{coll}' AND key IN (SELECT k FROM ({keys}));
         INSERT INTO spext_sync_dirty (coll, key, ver)
           SELECT '{coll}', k, (SELECT hlc FROM spext_sync_ctl WHERE id = 1) FROM ({keys})
           WHERE k IS NOT NULL AND k NOT IN (SELECT key FROM spext_sync_dirty WHERE coll = '{coll}');",
        tick_sql()
    )
}

/// 一条 UUIDv7（SQL 表达式，触发器里给新历史条目分配同步 id 用）。
pub(crate) fn uuid7_sql() -> String {
    let t = format!("printf('%012x', {NOW_MS_SQL})");
    format!(
        "(substr({t}, 1, 8) || '-' || substr({t}, 9, 4) || '-7' || substr(lower(hex(randomblob(2))), 2) || '-' || \
          substr('89ab', 1 + (random() & 3), 1) || substr(lower(hex(randomblob(2))), 2) || '-' || lower(hex(randomblob(6))))"
    )
}

/// 从本地库读出来的一条记录。
#[derive(Debug, Clone, PartialEq)]
pub enum Loaded {
    /// 有内容
    Live(Value),
    /// 删除标记
    Tomb,
    /// 本机忘掉了（不传播）
    Forget,
}

/// 合并一条远端记录的结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Applied {
    /// 写进去了
    Done,
    /// 依赖的记录还没到（改后文本先于条目到了），以后再试
    Defer,
    /// 不用写（本机已经忘掉了这条）
    Skip,
    /// 内容不合法（例如历史条目的主键不是 UUID）：不写、不记版本，计入拒收
    Reject,
}

/// 开同步 / 换同步空间时，本机已有的数据怎么处理。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Enroll {
    /// 同步空间变了才把已有数据全部标成待推送（删除标记只带一年以内的，协议 §6.3）。第一次开同步、换密钥用
    Auto,
    /// 同步空间变了也**不**上传已有数据：清掉待推送的，之后改动的才推（加入别人给的链接时，协议 §2.2）
    Skip,
    /// 不管空间变没变，把已有数据全部标成待推送（删除标记只带一年以内的）。加入时没上传、之后用户决定上传时用
    Existing,
    /// 服务端回退了：同一个空间，全部重推，**包括**一年以前的删除标记（协议 §5.5）
    Rewind,
}

/// 合并时顺带要告诉应用的事。
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ApplyEffects {
    /// 被远端删掉的历史条目的录音文件名（应用要删掉本机的录音文件）
    pub removed_files: Vec<String>,
}

/// 一个库怎么读写。
pub trait Adapter: Send {
    /// `history` / `lexicon`
    fn name(&self) -> &'static str;
    fn collections(&self) -> &'static [&'static str];
    /// 这个集合里删除压过并发的修改（不按后写覆盖）。历史记录用：用户删掉的一条，
    /// 不会因为另一台设备同时点了收藏又回来。
    fn delete_wins(&self, _coll: &str) -> bool {
        false
    }
    /// 建自己的表（如果应用还没建）、检查应用的表齐不齐。可以重复调用。触发器在 [`Adapter::triggers`] 里。
    fn install(&self, conn: &Connection) -> Result<()>;
    /// 这个库的触发器（`CREATE TRIGGER` 语句，名字都以 `spext_sync_` 开头）。
    fn triggers(&self) -> String;
    /// 触发器的版本：改了 [`Adapter::triggers`] 就加一，老库里的旧触发器会被删掉重建（见 [`install`]）。
    fn triggers_version(&self) -> u32;
    /// 重建触发器之前对一遍账：触发器不在的这段时间（停止同步期间）本机删掉的行，照触发器本来会做的记成「本机忘掉」。
    fn reconcile(&self, _conn: &Connection) -> Result<()> {
        Ok(())
    }
    /// 第一次开同步、换同步空间时：把还没有版本的行都标成脏，版本按行自己的更新时间。
    fn enroll(&self, conn: &Connection) -> Result<()>;
    fn load(&self, conn: &Connection, coll: &str, key: &str) -> Result<Loaded>;
    /// 写一条远端记录（`body` 为 `None` 是删除标记）。在引擎的事务里调用，触发器不会记。
    fn apply(
        &self,
        conn: &Connection,
        coll: &str,
        key: &str,
        body: Option<&Value>,
        fx: &mut ApplyEffects,
    ) -> Result<Applied>;
}

/// 一条脏记录。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dirty {
    pub coll: String,
    pub key: String,
    pub ver: u64,
    pub tomb: bool,
}

/// 本地这份记录的版本。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowMeta {
    pub ver: u64,
    pub dev: String,
    pub deleted: bool,
    pub gone: bool,
}

/// 一个接上同步的本地库。
pub struct LocalDb {
    pub conn: Connection,
    pub adapter: Box<dyn Adapter>,
    /// 本机在同步空间里的设备 id（比较版本时脏记录算本机的）
    pub device: String,
}

/// 远端来的一条（已解密）。
#[derive(Debug, Clone, PartialEq)]
pub struct Incoming {
    pub coll: String,
    pub key: String,
    pub ver: u64,
    pub dev: String,
    pub body: Option<Value>,
}

/// 合并一条的结果（给引擎记账）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Merge {
    /// 远端的新，写进来了
    Applied,
    /// 本地的一样新或更新，没动
    KeptLocal,
    /// 本机忘掉了，没写
    Skipped,
    /// 依赖还没到
    Deferred,
    /// 内容不合法，不写
    Rejected,
    /// 写本地库时出错（只回滚了这一条，别的照常）。里面是错误的种类，不含用户内容
    Failed(String),
}

/// 写本地库的错误是不是「环境」的问题（库被锁、磁盘满、读写失败）：这种不是某一条记录的错，
/// 整批停下、过一会儿重试；别的错（约束、类型）只算这一条失败。
pub fn is_environmental(e: &rusqlite::Error) -> bool {
    use rusqlite::ErrorCode::*;
    matches!(
        e,
        rusqlite::Error::SqliteFailure(f, _) if matches!(
            f.code,
            DatabaseBusy | DatabaseLocked | OutOfMemory | SystemIoFailure | DiskFull
                | CannotOpen | ReadOnly | FileLockingProtocolFailed | NotADatabase
                | DatabaseCorrupt | PermissionDenied | OperationInterrupted
        )
    )
}

/// 给日志和报错用的错误说明：不带用户内容（SQLite 的语法错误会把语句原文带出来，里面可能有远端写进来的内容）。
pub fn describe_error(e: &rusqlite::Error) -> String {
    match e {
        rusqlite::Error::SqliteFailure(f, msg) => {
            let safe = msg
                .as_deref()
                .filter(|m| !m.contains(['"', '\'', '\0']) && m.len() < 200);
            match safe {
                Some(m) => format!("{:?} ({}): {m}", f.code, f.extended_code),
                None => format!("{:?} ({})", f.code, f.extended_code),
            }
        }
        rusqlite::Error::InvalidColumnType(i, name, t) => {
            format!("invalid column type {t} at {i} ({name})")
        }
        rusqlite::Error::InvalidColumnName(n) => format!("invalid column name {n}"),
        rusqlite::Error::QueryReturnedNoRows => "query returned no rows".into(),
        other => {
            // 别的种类只给名字
            let d = format!("{other:?}");
            d.split(['(', ' ', '{'])
                .next()
                .unwrap_or("error")
                .to_string()
        }
    }
}

/// 这个库里同步用的触发器（名字以 `spext_sync_` 开头）。
fn sync_triggers(conn: &Connection) -> Result<Vec<String>> {
    conn.prepare(
        "SELECT name FROM sqlite_master WHERE type = 'trigger' AND name LIKE 'spext\\_sync\\_%' ESCAPE '\\'",
    )?
    .query_map([], |r| r.get(0))?
    .collect()
}

fn has_ctl_column(conn: &Connection, column: &str) -> Result<bool> {
    conn.query_row(
        "SELECT COUNT(*) > 0 FROM pragma_table_info('spext_sync_ctl') WHERE name = ?1",
        [column],
        |r| r.get(0),
    )
}

/// 建同步表和触发器，不打开同步（[`LocalDb::open`]、[`LocalDb::enable`] 会调）。可以重复调用。
///
/// 触发器带版本（`spext_sync_ctl.triggers`）：版本和个数都对得上就不动；否则在一个事务里
/// **先删掉这个库里所有 `spext_sync_` 开头的触发器**、对一遍账（[`Adapter::reconcile`]），再按当前版本建。
/// 这样以后改了触发器，老用户的库里不会留着旧的。
pub fn install(conn: &Connection, adapter: &dyn Adapter) -> Result<()> {
    conn.execute_batch(COMMON_SQL)?;
    // 加版本列之前建的库
    if !has_ctl_column(conn, "triggers")? {
        conn.execute_batch(
            "ALTER TABLE spext_sync_ctl ADD COLUMN triggers INTEGER NOT NULL DEFAULT 0",
        )?;
    }
    adapter.install(conn)?;
    let sql = adapter.triggers();
    let want = sql.matches("CREATE TRIGGER ").count();
    let version: i64 = conn.query_row(
        "SELECT triggers FROM spext_sync_ctl WHERE id = 1",
        [],
        |r| r.get(0),
    )?;
    let have = sync_triggers(conn)?;
    if version == i64::from(adapter.triggers_version()) && have.len() == want {
        return Ok(());
    }
    let tx = conn.unchecked_transaction()?;
    for name in &have {
        tx.execute_batch(&format!("DROP TRIGGER IF EXISTS \"{name}\";"))?;
    }
    adapter.reconcile(&tx)?;
    tx.execute_batch(&sql)?;
    tx.execute(
        "UPDATE spext_sync_ctl SET triggers = ?1 WHERE id = 1",
        params![adapter.triggers_version()],
    )?;
    tx.commit()
}

/// 停止同步：删掉触发器（之后本机写库不再记任何东西）、关掉同步、清掉待推送。
///
/// 留着的：条目的同步 id（再开同步时同一条历史还是同一个 id，服务端上不会变成两条）、删除标记和「本机忘掉」的记录。
/// 别的版本记录删掉：再开同步时这些行按自己的更新时间重新算版本（和第一次开同步一样「最近改过的赢」），
/// 停着期间改过的也能推上去。库里没有同步表时什么都不做。
pub fn uninstall(conn: &Connection) -> Result<()> {
    let installed: bool = conn.query_row(
        "SELECT COUNT(*) > 0 FROM sqlite_master WHERE type = 'table' AND name = 'spext_sync_ctl'",
        [],
        |r| r.get(0),
    )?;
    if !installed {
        return Ok(());
    }
    let tx = Transaction::new_unchecked(conn, TransactionBehavior::Immediate)?;
    for name in sync_triggers(&tx)? {
        tx.execute_batch(&format!("DROP TRIGGER IF EXISTS \"{name}\";"))?;
    }
    if !has_ctl_column(&tx, "triggers")? {
        tx.execute_batch(
            "ALTER TABLE spext_sync_ctl ADD COLUMN triggers INTEGER NOT NULL DEFAULT 0",
        )?;
    }
    tx.execute_batch(
        "UPDATE spext_sync_ctl SET enabled = 0, applying = 0, space = '', triggers = 0 WHERE id = 1;
         DELETE FROM spext_sync_dirty;
         DELETE FROM spext_sync_rows WHERE gone = 0 AND deleted = 0;",
    )?;
    tx.commit()
}

impl LocalDb {
    pub fn open(path: &Path, adapter: Box<dyn Adapter>) -> Result<Self> {
        let conn = Connection::open(path)?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        // 合并时每条记录一个保存点：子日志放内存里，不然每条都要写一次临时文件（5 万条的全量拉取慢一倍）
        conn.pragma_update(None, "temp_store", "MEMORY")?;
        Self::with_conn(conn, adapter)
    }

    pub fn with_conn(conn: Connection, adapter: Box<dyn Adapter>) -> Result<Self> {
        install(&conn, adapter.as_ref())?;
        Ok(Self {
            conn,
            adapter,
            device: String::new(),
        })
    }

    pub fn handles(&self, coll: &str) -> bool {
        self.adapter.collections().contains(&coll)
    }

    pub fn set_fake_now(&self, ms: Option<i64>) -> Result<()> {
        self.conn.execute(
            "UPDATE spext_sync_ctl SET fake_now = ?1 WHERE id = 1",
            params![ms],
        )?;
        Ok(())
    }

    pub fn enabled(&self) -> Result<bool> {
        self.conn
            .query_row("SELECT enabled FROM spext_sync_ctl WHERE id = 1", [], |r| {
                r.get::<_, i64>(0)
            })
            .map(|v| v != 0)
    }

    pub fn space(&self) -> Result<String> {
        self.conn
            .query_row("SELECT space FROM spext_sync_ctl WHERE id = 1", [], |r| {
                r.get(0)
            })
    }

    pub fn clock(&self) -> Result<u64> {
        self.conn
            .query_row("SELECT hlc FROM spext_sync_ctl WHERE id = 1", [], |r| {
                r.get::<_, i64>(0)
            })
            .map(|v| v as u64)
    }

    /// 把时钟推到至少 `ver`。
    pub fn observe(&self, ver: u64) -> Result<()> {
        self.conn.execute(
            "UPDATE spext_sync_ctl SET hlc = MAX(hlc, ?1) WHERE id = 1",
            params![ver.min(hlc::MAX) as i64],
        )?;
        Ok(())
    }

    /// 停止同步：删掉触发器，见 [`uninstall`]。
    pub fn uninstall(&self) -> Result<()> {
        uninstall(&self.conn)
    }

    /// 关掉同步：触发器不再记。元数据留着（再开时用）。
    pub fn disable(&self) -> Result<()> {
        self.conn
            .execute("UPDATE spext_sync_ctl SET enabled = 0 WHERE id = 1", [])?;
        Ok(())
    }

    /// 开同步并对准同步空间。按 `mode` 把已有数据重新标成脏（见 [`Enroll`]）：
    /// 有版本的按原来的版本，没版本的按行自己的更新时间。返回同步空间是否变了。
    pub fn enable(&mut self, space: &str, now_ms: i64, mode: Enroll) -> Result<bool> {
        // 停止同步时触发器被删掉了（[`uninstall`]），再开时先建回来
        install(&self.conn, self.adapter.as_ref())?;
        let changed = self.space()? != space;
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        Self::enroll_in(&tx, self.adapter.as_ref(), changed, now_ms, mode)?;
        tx.execute(
            "UPDATE spext_sync_ctl SET enabled = 1, space = ?1 WHERE id = 1",
            params![space],
        )?;
        tx.commit()?;
        Ok(changed)
    }

    /// 如果按 `mode` 对准 `space`，会有多少条要推送（只算，不改库：在事务里做一遍再回滚）。
    pub fn enroll_preview(&mut self, space: &str, now_ms: i64, mode: Enroll) -> Result<u64> {
        let changed = self.space()? != space;
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        Self::enroll_in(&tx, self.adapter.as_ref(), changed, now_ms, mode)?;
        let n: i64 = tx.query_row("SELECT COUNT(*) FROM spext_sync_dirty", [], |r| r.get(0))?;
        tx.rollback()?;
        Ok(n as u64)
    }

    fn enroll_in(
        tx: &Connection,
        adapter: &dyn Adapter,
        changed: bool,
        now_ms: i64,
        mode: Enroll,
    ) -> Result<()> {
        let all = match mode {
            Enroll::Auto => changed,
            Enroll::Skip => {
                if changed {
                    // 加入别的空间但不上传已有数据：上一个空间没推完的也不推到新空间
                    tx.execute("DELETE FROM spext_sync_dirty", [])?;
                }
                false
            }
            Enroll::Existing | Enroll::Rewind => true,
        };
        if all {
            // 回退时一年以前的删除标记也要带上：服务端从备份恢复后可能正好丢了它们，不带的话删掉的东西会复活
            let horizon = if mode == Enroll::Rewind {
                0
            } else {
                hlc::from_ms(now_ms.saturating_sub(TOMBSTONE_CARRY_MS)) as i64
            };
            // 有版本的：按原版本重推（忘掉的不推；太老的删除标记不带）
            tx.execute(
                "INSERT INTO spext_sync_dirty (coll, key, ver, tomb)
                 SELECT coll, key, ver, deleted FROM spext_sync_rows
                 WHERE gone = 0 AND (deleted = 0 OR ver >= ?1)
                 ON CONFLICT(coll, key) DO UPDATE SET ver = MAX(spext_sync_dirty.ver, excluded.ver),
                    tomb = MAX(spext_sync_dirty.tomb, excluded.tomb)",
                params![horizon],
            )?;
            adapter.enroll(tx)?;
            // 时钟至少要到已有的最大版本
            tx.execute(
                &format!("UPDATE spext_sync_ctl SET hlc = MIN(MAX(hlc, COALESCE((SELECT MAX(ver) FROM spext_sync_dirty), 0)), {HLC_MAX_SQL}) WHERE id = 1"),
                [],
            )?;
        }
        Ok(())
    }

    /// 待推送的最大版本号（没有为 0）。
    pub fn max_dirty_ver(&self) -> Result<u64> {
        self.conn
            .query_row(
                "SELECT COALESCE(MAX(ver), 0) FROM spext_sync_dirty",
                [],
                |r| r.get::<_, i64>(0),
            )
            .map(|v| v.max(0) as u64)
    }

    /// 时钟曾经快过（改动的版本号超前服务器太多、推不上去），现在钟已经对了：
    /// 把版本号大于 `limit` 的待推送改成从 `base` 往后的新版本，时钟退回来。这些版本没有被服务端收下过，
    /// 别的设备没见过，改掉是安全的。返回改了几条。
    pub fn rebase_future(&self, limit: u64, base: u64) -> Result<u64> {
        let rows: Vec<(String, String)> = self
            .conn
            .prepare("SELECT coll, key FROM spext_sync_dirty WHERE ver > ?1 ORDER BY ver")?
            .query_map(params![limit as i64], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<_>>()?;
        if rows.is_empty() {
            return Ok(0);
        }
        // 新版本不能比本机已经确认过的（推上去的、合并进来的）版本小
        let known: i64 = self.conn.query_row(
            "SELECT COALESCE(MAX(ver), 0) FROM spext_sync_rows WHERE ver <= ?1",
            params![limit as i64],
            |r| r.get(0),
        )?;
        let mut v = base.max(known.max(0) as u64);
        let tx = self.conn.unchecked_transaction()?;
        for (coll, key) in &rows {
            v = v.saturating_add(1);
            tx.execute(
                "UPDATE spext_sync_dirty SET ver = ?3 WHERE coll = ?1 AND key = ?2",
                params![coll, key, v as i64],
            )?;
        }
        tx.execute(
            "UPDATE spext_sync_ctl SET hlc = ?1 WHERE id = 1",
            params![v as i64],
        )?;
        tx.commit()?;
        Ok(rows.len() as u64)
    }

    pub fn dirty_count(&self) -> Result<u64> {
        self.conn
            .query_row("SELECT COUNT(*) FROM spext_sync_dirty", [], |r| {
                r.get::<_, i64>(0)
            })
            .map(|v| v as u64)
    }

    /// 取一批脏记录（按版本从旧到新）。
    pub fn dirty_batch(&self, limit: usize, skip: &[(String, String)]) -> Result<Vec<Dirty>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT coll, key, ver, tomb FROM spext_sync_dirty ORDER BY ver LIMIT ?1",
        )?;
        let rows = stmt
            .query_map(params![(limit + skip.len()) as i64], |r| {
                Ok(Dirty {
                    coll: r.get(0)?,
                    key: r.get(1)?,
                    ver: r.get::<_, i64>(2)? as u64,
                    tomb: r.get::<_, i64>(3)? != 0,
                })
            })?
            .collect::<Result<Vec<_>>>()?;
        Ok(rows
            .into_iter()
            .filter(|d| !skip.iter().any(|(c, k)| *c == d.coll && *k == d.key))
            .take(limit)
            .collect())
    }

    pub fn meta(&self, coll: &str, key: &str) -> Result<Option<RowMeta>> {
        self.conn
            .prepare_cached(
                "SELECT ver, dev, deleted, gone FROM spext_sync_rows WHERE coll = ?1 AND key = ?2",
            )?
            .query_row(params![coll, key], |r| {
                Ok(RowMeta {
                    ver: r.get::<_, i64>(0)? as u64,
                    dev: r.get(1)?,
                    deleted: r.get::<_, i64>(2)? != 0,
                    gone: r.get::<_, i64>(3)? != 0,
                })
            })
            .optional()
    }

    fn set_meta(
        conn: &Connection,
        coll: &str,
        key: &str,
        ver: u64,
        dev: &str,
        deleted: bool,
        gone: bool,
    ) -> Result<()> {
        conn.prepare_cached(
            "INSERT INTO spext_sync_rows (coll, key, ver, dev, deleted, gone) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(coll, key) DO UPDATE SET ver = excluded.ver, dev = excluded.dev,
                deleted = excluded.deleted, gone = excluded.gone",
        )?
        .execute(params![coll, key, ver as i64, dev, deleted, gone])?;
        Ok(())
    }

    /// 读出一条脏记录要推的内容。本机忘掉的直接清掉脏标记（有版本的记成 gone），返回 `None`。
    pub fn load_for_push(&self, d: &Dirty) -> Result<Option<Loaded>> {
        let loaded = if d.tomb {
            Loaded::Tomb
        } else {
            self.adapter.load(&self.conn, &d.coll, &d.key)?
        };
        if loaded == Loaded::Forget {
            self.conn.execute(
                "UPDATE spext_sync_rows SET gone = 1 WHERE coll = ?1 AND key = ?2",
                params![d.coll, d.key],
            )?;
            self.clear_dirty(&d.coll, &d.key, d.ver)?;
            return Ok(None);
        }
        Ok(Some(loaded))
    }

    /// 推上去了（存下、重复、或服务端有更新的）：记下版本，清掉不比它新的脏标记。
    pub fn mark_pushed(&self, d: &Dirty, ver: u64, dev: &str, deleted: bool) -> Result<()> {
        Self::set_meta(&self.conn, &d.coll, &d.key, ver, dev, deleted, false)?;
        self.clear_dirty(&d.coll, &d.key, d.ver)
    }

    /// 在一个事务里做一批本地写（推送成功后批量记版本用；逐条自动提交时每条都要落盘一次）。
    /// 写事务一律 `BEGIN IMMEDIATE`：先读后写的延迟事务在别的连接（应用自己、iOS 上的另一个进程）
    /// 中间提交过时会直接 `SQLITE_BUSY`，不走 busy timeout。
    pub fn in_tx<T>(&self, f: impl FnOnce(&Self) -> Result<T>) -> Result<T> {
        let tx = Transaction::new_unchecked(&self.conn, TransactionBehavior::Immediate)?;
        let r = f(self)?;
        tx.commit()?;
        Ok(r)
    }

    /// 推不上去（单条太大）：清掉脏标记，不记版本。
    pub fn drop_dirty(&self, d: &Dirty) -> Result<()> {
        self.clear_dirty(&d.coll, &d.key, d.ver)
    }

    fn clear_dirty(&self, coll: &str, key: &str, ver: u64) -> Result<()> {
        self.conn
            .prepare_cached(
                "DELETE FROM spext_sync_dirty WHERE coll = ?1 AND key = ?2 AND ver <= ?3",
            )?
            .execute(params![coll, key, ver as i64])?;
        Ok(())
    }

    /// 合并一批远端记录：一个事务，触发器不记。
    pub fn merge_batch(
        &mut self,
        records: &[Incoming],
        fx: &mut ApplyEffects,
    ) -> Result<Vec<Merge>> {
        let tx = self.conn.transaction()?;
        tx.execute("UPDATE spext_sync_ctl SET applying = 1 WHERE id = 1", [])?;
        let mut out = Vec::with_capacity(records.len());
        let mut max_ver = 0;
        for r in records {
            // 每条一个保存点：一条写不进去（坏数据、约束冲突）只回滚这一条，不让整批、整个同步空间卡住
            tx.prepare_cached("SAVEPOINT spext_sync_rec")?.execute([])?;
            let mut one = ApplyEffects::default();
            match Self::merge_one(&tx, self.adapter.as_ref(), &self.device, r, &mut one) {
                Ok(m) => {
                    tx.prepare_cached("RELEASE spext_sync_rec")?.execute([])?;
                    if !matches!(m, Merge::Deferred | Merge::Rejected) {
                        max_ver = max_ver.max(r.ver);
                    }
                    fx.removed_files.extend(one.removed_files);
                    out.push(m);
                }
                Err(e) => {
                    tx.execute_batch("ROLLBACK TO spext_sync_rec; RELEASE spext_sync_rec")?;
                    if is_environmental(&e) {
                        return Err(e);
                    }
                    out.push(Merge::Failed(describe_error(&e)));
                }
            }
        }
        tx.execute(
            "UPDATE spext_sync_ctl SET applying = 0, hlc = MAX(hlc, ?1) WHERE id = 1",
            params![max_ver.min(hlc::MAX) as i64],
        )?;
        tx.commit()?;
        Ok(out)
    }

    fn merge_one(
        conn: &Connection,
        adapter: &dyn Adapter,
        me: &str,
        r: &Incoming,
        fx: &mut ApplyEffects,
    ) -> Result<Merge> {
        let meta = conn
            .prepare_cached(
                "SELECT ver, dev, gone, deleted FROM spext_sync_rows WHERE coll = ?1 AND key = ?2",
            )?
            .query_row(params![r.coll, r.key], |row| {
                Ok((
                    row.get::<_, i64>(0)? as u64,
                    row.get::<_, String>(1)?,
                    row.get::<_, i64>(2)? != 0,
                    row.get::<_, i64>(3)? != 0,
                ))
            })
            .optional()?;
        let dirty: Option<(u64, bool)> = conn
            .prepare_cached("SELECT ver, tomb FROM spext_sync_dirty WHERE coll = ?1 AND key = ?2")?
            .query_row(params![r.coll, r.key], |row| {
                Ok((row.get::<_, i64>(0)? as u64, row.get::<_, i64>(1)? != 0))
            })
            .optional()?;
        // 本地这份的版本：有脏标记时是本机还没推上去的改动，设备算本机
        let (local_ver, local_dev, local_deleted) = match (&meta, dirty) {
            (Some((v, d, _, del)), Some((dv, _))) if *v > dv => (*v, d.clone(), *del),
            (_, Some((dv, tomb))) => (dv, me.to_string(), tomb),
            (Some((v, d, _, del)), None) => (*v, d.clone(), *del),
            (None, None) => (0, String::new(), false),
        };
        let gone = meta.as_ref().is_some_and(|m| m.2);
        let deleted = r.body.is_none();
        let newer = hlc::newer(r.ver, &r.dev, local_ver, &local_dev);
        if adapter.delete_wins(&r.coll) && !gone && (meta.is_some() || dirty.is_some()) {
            // 一边是删除、一边是修改：删除赢。删除标记要盖过对方的版本（服务端每条只留最新的一份，
            // 以后新加入的设备只看得到它），所以重新打一个更新的删除标记推上去。
            let restamp = |conn: &Connection| -> Result<()> {
                let v = r.ver.max(local_ver).saturating_add(1).min(hlc::MAX);
                conn.execute(
                    "UPDATE spext_sync_ctl SET hlc = MAX(hlc, ?1) WHERE id = 1",
                    params![v as i64],
                )?;
                conn.execute(
                    "INSERT INTO spext_sync_dirty (coll, key, ver, tomb) VALUES (?1, ?2, ?3, 1)
                     ON CONFLICT(coll, key) DO UPDATE SET ver = excluded.ver, tomb = 1",
                    params![r.coll, r.key, v as i64],
                )?;
                Ok(())
            };
            if local_deleted && !deleted {
                if newer {
                    restamp(conn)?;
                }
                return Ok(Merge::KeptLocal);
            }
            if deleted && !local_deleted && !newer {
                let applied = adapter.apply(conn, &r.coll, &r.key, None, fx)?;
                if applied == Applied::Reject {
                    return Ok(Merge::Rejected);
                }
                debug_assert!(applied != Applied::Defer);
                Self::set_meta(conn, &r.coll, &r.key, r.ver, &r.dev, true, false)?;
                restamp(conn)?;
                return Ok(Merge::Applied);
            }
        }
        if !newer {
            return Ok(Merge::KeptLocal);
        }
        if gone {
            Self::set_meta(conn, &r.coll, &r.key, r.ver, &r.dev, deleted, true)?;
            conn.execute(
                "DELETE FROM spext_sync_dirty WHERE coll = ?1 AND key = ?2",
                params![r.coll, r.key],
            )?;
            return Ok(Merge::Skipped);
        }
        let applied = adapter.apply(conn, &r.coll, &r.key, r.body.as_ref(), fx)?;
        match applied {
            Applied::Defer => Ok(Merge::Deferred),
            Applied::Reject => Ok(Merge::Rejected),
            Applied::Done | Applied::Skip => {
                Self::set_meta(
                    conn,
                    &r.coll,
                    &r.key,
                    r.ver,
                    &r.dev,
                    deleted,
                    applied == Applied::Skip,
                )?;
                conn.execute(
                    "DELETE FROM spext_sync_dirty WHERE coll = ?1 AND key = ?2",
                    params![r.coll, r.key],
                )?;
                Ok(if applied == Applied::Done {
                    Merge::Applied
                } else {
                    Merge::Skipped
                })
            }
        }
    }
}

/// 换同步空间时，多老的删除标记还带到新空间去（一年）。
pub const TOMBSTONE_CARRY_MS: i64 = 365 * 24 * 3600 * 1000;

/// 依赖的父记录在本机已经是删除标记或被忘掉了（子记录不用再等它）。
pub(crate) fn parent_gone(conn: &Connection, coll: &str, key: &str) -> Result<bool> {
    Ok(conn
        .prepare_cached(
            "SELECT deleted = 1 OR gone = 1 FROM spext_sync_rows WHERE coll = ?1 AND key = ?2",
        )?
        .query_row(params![coll, key], |r| r.get::<_, bool>(0))
        .optional()?
        .unwrap_or(false))
}

/// 拼复合主键。
pub fn join_key(parts: &[&str]) -> String {
    parts.join(&SEP.to_string())
}

/// 拆复合主键。
pub fn split_key(key: &str) -> Vec<&str> {
    key.split(SEP).collect()
}

/// 给显式删除打标记（触发器之外的路径，例如用户删了一条历史）。同步没开时什么都不做。
pub(crate) fn mark_tomb(conn: &Connection, coll: &str, key: &str) -> Result<()> {
    let enabled: bool = conn
        .query_row("SELECT enabled FROM spext_sync_ctl WHERE id = 1", [], |r| {
            r.get::<_, i64>(0)
        })
        .optional()?
        .is_some_and(|v| v != 0);
    if !enabled {
        return Ok(());
    }
    conn.execute_batch(&tick_sql())?;
    conn.execute(
        "INSERT INTO spext_sync_dirty (coll, key, ver, tomb)
         VALUES (?1, ?2, (SELECT hlc FROM spext_sync_ctl WHERE id = 1), 1)
         ON CONFLICT(coll, key) DO UPDATE SET ver = excluded.ver, tomb = 1",
        params![coll, key],
    )?;
    // 用户的删除不是「本机忘掉」：之后别的设备有更新的改动时照后写覆盖处理
    conn.execute(
        "UPDATE spext_sync_rows SET gone = 0 WHERE coll = ?1 AND key = ?2",
        params![coll, key],
    )?;
    Ok(())
}
