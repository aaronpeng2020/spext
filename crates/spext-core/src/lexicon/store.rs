//! 词库的存储：一个 SQLite 文件（桌面端是应用数据目录下的 `spext.db`），表结构见 docs/m2.md「数据模型」。
//!
//! 按以后多端同步（PLAN 5.6）的要求：主键 UUIDv7、每行 `updated_at`、删除只打标记、
//! 计数按设备分别记（`device_id` 第一次打开时生成），读的时候求和。

use super::{
    clean_term, match_key, now_ms, pinyin, PairInfo, PairSource, Snapshot, Source, TermInfo,
};
use rusqlite::{params, Connection, OptionalExtension, Transaction, TransactionBehavior};
use serde::Serialize;
use std::path::Path;

#[derive(Debug)]
pub enum Error {
    Db(rusqlite::Error),
    /// 输入不合法（空词、错词和对词一样……），给界面看的说明
    Invalid(&'static str),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Db(e) => write!(f, "database error: {e}"),
            Error::Invalid(code) => write!(f, "{code}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<rusqlite::Error> for Error {
    fn from(e: rusqlite::Error) -> Self {
        Error::Db(e)
    }
}

pub type Result<T> = std::result::Result<T, Error>;

/// 一个改正对最多留几条上下文样例。
pub const MAX_EXAMPLES: usize = 5;

/// 词条最长多少字（防止把整句话加进来）。
pub const MAX_TERM_CHARS: usize = 32;

const MIGRATIONS: &[&str] = &[
    // 1：M2 工作包 1
    "CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
     CREATE TABLE lexicon (
        id TEXT PRIMARY KEY,
        term TEXT NOT NULL,
        term_key TEXT NOT NULL UNIQUE,
        pinyin TEXT NOT NULL,
        weight REAL NOT NULL,
        source TEXT NOT NULL,
        created_at INTEGER NOT NULL,
        updated_at INTEGER NOT NULL,
        deleted INTEGER NOT NULL DEFAULT 0
     );
     CREATE TABLE lexicon_usage (
        term_id TEXT NOT NULL,
        device_id TEXT NOT NULL,
        uses INTEGER NOT NULL,
        last_used_at INTEGER,
        updated_at INTEGER NOT NULL,
        PRIMARY KEY (term_id, device_id)
     );
     CREATE TABLE corrections (
        id TEXT PRIMARY KEY,
        wrong TEXT NOT NULL,
        right TEXT NOT NULL,
        wrong_key TEXT NOT NULL,
        right_key TEXT NOT NULL,
        pinyin_key TEXT NOT NULL,
        source TEXT NOT NULL,
        confirmed INTEGER NOT NULL DEFAULT 0,
        created_at INTEGER NOT NULL,
        updated_at INTEGER NOT NULL,
        deleted INTEGER NOT NULL DEFAULT 0,
        UNIQUE (wrong_key, right_key)
     );
     CREATE TABLE correction_counts (
        pair_id TEXT NOT NULL,
        device_id TEXT NOT NULL,
        count INTEGER NOT NULL,
        updated_at INTEGER NOT NULL,
        PRIMARY KEY (pair_id, device_id)
     );
     CREATE TABLE correction_examples (
        id TEXT PRIMARY KEY,
        pair_id TEXT NOT NULL,
        context TEXT NOT NULL,
        created_at INTEGER NOT NULL,
        updated_at INTEGER NOT NULL,
        deleted INTEGER NOT NULL DEFAULT 0
     );
     CREATE INDEX correction_examples_pair ON correction_examples (pair_id);
     CREATE TABLE history_terms (
        term_key TEXT PRIMARY KEY,
        term TEXT NOT NULL,
        count INTEGER NOT NULL,
        docs INTEGER NOT NULL,
        last_seen INTEGER NOT NULL
     );",
    // 2：M2 工作包 2（从用户的修改中学习）
    "ALTER TABLE corrections ADD COLUMN disabled INTEGER NOT NULL DEFAULT 0;
     ALTER TABLE correction_counts ADD COLUMN rejected INTEGER NOT NULL DEFAULT 0;
     ALTER TABLE correction_examples ADD COLUMN negative INTEGER NOT NULL DEFAULT 0;
     CREATE TABLE learn_events (
        id TEXT PRIMARY KEY,
        entry TEXT NOT NULL,
        kind TEXT NOT NULL,
        target TEXT NOT NULL,
        created_at INTEGER NOT NULL
     );
     CREATE INDEX learn_events_entry ON learn_events (entry);",
    // 3：M3 工作包 2（被接受的联想；只在本机，不同步，所以用自增的 rowid 当水位线）
    "CREATE TABLE autocomplete_accepted (
        id TEXT PRIMARY KEY,
        text TEXT NOT NULL,
        app TEXT NOT NULL DEFAULT '',
        created_at INTEGER NOT NULL
     );",
];

/// 界面上的一个词条。
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TermRow {
    pub id: String,
    pub term: String,
    pub pinyin: String,
    pub source: Source,
    pub weight: f64,
    pub uses: u64,
    pub last_used_at: Option<i64>,
    pub created_at: i64,
    pub updated_at: i64,
}

/// 界面上的一个改正对。
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PairRow {
    pub id: String,
    pub wrong: String,
    pub right: String,
    pub pinyin: String,
    pub source: PairSource,
    pub confirmed: bool,
    pub count: u64,
    /// 被否定的次数（各设备之和）
    pub rejected: u64,
    pub disabled: bool,
    /// 改对时的句子，新的在前
    pub examples: Vec<String>,
    /// 被否定时的句子，新的在前
    pub counter_examples: Vec<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

/// 按「错词、对词」查到的改正对（包括删掉的）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PairState {
    pub id: String,
    pub deleted: bool,
    pub count: u64,
    pub rejected: u64,
}

/// 每条历史学到了什么（[`super::learn`] 撤回时用）。只在本机，不同步。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventKind {
    /// 改正对次数 +1（target 是改正对 id）
    Confirm,
    /// 改正对被否定 +1（target 是改正对 id）
    Reject,
    /// 词条使用次数 +1（target 是词条 id）
    Use,
    /// 加了一条上下文样例（target 是样例 id）
    Example,
}

impl EventKind {
    fn code(self) -> &'static str {
        match self {
            Self::Confirm => "confirm",
            Self::Reject => "reject",
            Self::Use => "use",
            Self::Example => "example",
        }
    }

    fn from_code(s: &str) -> Option<Self> {
        Some(match s {
            "confirm" => Self::Confirm,
            "reject" => Self::Reject,
            "use" => Self::Use,
            "example" => Self::Example,
            _ => return None,
        })
    }
}

/// 历史统计的中间结果。
#[derive(Debug, Clone, PartialEq)]
pub struct HistoryTerm {
    pub key: String,
    pub term: String,
    pub count: u64,
    pub docs: u64,
    pub last_seen: i64,
}

pub struct Store {
    conn: Connection,
    device: String,
}

fn new_id() -> String {
    uuid::Uuid::now_v7().to_string()
}

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        let conn = Connection::open(path)?;
        conn.busy_timeout(std::time::Duration::from_secs(2))?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        Self::init(conn)
    }

    pub fn open_in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Self> {
        let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        for (i, sql) in MIGRATIONS.iter().enumerate() {
            let v = i as i64 + 1;
            if version < v {
                // 先拿写锁再核对一次版本：iOS 上主应用和键盘两个进程可能同时第一次打开同一个库（docs/m6.md）
                let tx = Transaction::new_unchecked(&conn, TransactionBehavior::Immediate)?;
                let now: i64 = tx.query_row("PRAGMA user_version", [], |r| r.get(0))?;
                if now < v {
                    tx.execute_batch(&format!("{sql}; PRAGMA user_version = {v};"))?;
                }
                tx.commit()?;
            }
        }
        let mut store = Store {
            conn,
            device: String::new(),
        };
        store.device = match store.meta("device_id")? {
            Some(d) => d,
            None => {
                let d = new_id();
                store.set_meta("device_id", &d)?;
                d
            }
        };
        Ok(store)
    }

    pub fn device_id(&self) -> &str {
        &self.device
    }

    /// SQLite 的 `PRAGMA data_version`：别的连接（别的进程）提交过改动就会变，自己的改动不变。
    /// iOS 的主应用和键盘共用一个库，键盘据此判断词库索引要不要重建（docs/m6.md）。
    pub fn data_version(&self) -> Result<i64> {
        Ok(self
            .conn
            .query_row("PRAGMA data_version", [], |r| r.get(0))?)
    }

    pub fn meta(&self, key: &str) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| r.get(0))
            .optional()?)
    }

    pub fn set_meta(&self, key: &str, value: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO meta (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    // -----------------------------------------------------------------------
    // 词条
    // -----------------------------------------------------------------------

    fn validate_term(term: &str) -> Result<String> {
        let term = clean_term(term);
        if match_key(&term).is_empty() {
            return Err(Error::Invalid("empty"));
        }
        if term.chars().count() > MAX_TERM_CHARS {
            return Err(Error::Invalid("too_long"));
        }
        Ok(term)
    }

    /// 加一个词。已有（写法归一后相同）就返回已有的 id；用户手动加的会把来源升级为「手动添加」。
    /// 用户删过的词：从历史统计来的不再加回来（返回 `None`），其他来源（用户自己又加了）恢复。
    pub fn add_term(&self, term: &str, source: Source) -> Result<Option<String>> {
        let term = Self::validate_term(term)?;
        let key = match_key(&term);
        let now = now_ms();
        let existing: Option<(String, String, bool)> = self
            .conn
            .query_row(
                "SELECT id, source, deleted FROM lexicon WHERE term_key = ?1",
                [&key],
                |r| Ok((r.get(0)?, r.get(1)?, r.get::<_, i64>(2)? != 0)),
            )
            .optional()?;
        match existing {
            Some((id, _, true)) if source == Source::History => {
                let _ = id;
                Ok(None)
            }
            Some((id, _, true)) => {
                self.conn.execute(
                    "UPDATE lexicon SET deleted = 0, term = ?2, source = ?3, weight = ?4, updated_at = ?5 WHERE id = ?1",
                    params![id, term, source.code(), source.default_weight(), now],
                )?;
                Ok(Some(id))
            }
            Some((id, old, false)) => {
                if source == Source::Manual && Source::from_code(&old) != Source::Manual {
                    self.conn.execute(
                        "UPDATE lexicon SET source = 'manual', weight = MAX(weight, ?2), updated_at = ?3 WHERE id = ?1",
                        params![id, Source::Manual.default_weight(), now],
                    )?;
                }
                Ok(Some(id))
            }
            None => {
                let id = new_id();
                self.conn.execute(
                    "INSERT INTO lexicon (id, term, term_key, pinyin, weight, source, created_at, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)",
                    params![id, term, key, pinyin::display(&term), source.default_weight(), source.code(), now],
                )?;
                Ok(Some(id))
            }
        }
    }

    /// 改一个词的写法。改成和另一个已有的词一样时报 `duplicate`。
    pub fn update_term(&self, id: &str, term: &str) -> Result<()> {
        let term = Self::validate_term(term)?;
        let key = match_key(&term);
        let clash: Option<String> = self
            .conn
            .query_row(
                "SELECT id FROM lexicon WHERE term_key = ?1 AND id != ?2 AND deleted = 0",
                params![key, id],
                |r| r.get(0),
            )
            .optional()?;
        if clash.is_some() {
            return Err(Error::Invalid("duplicate"));
        }
        // 墓碑占着这个写法：真删掉墓碑（它代表的词现在由这条接替）
        self.conn.execute(
            "DELETE FROM lexicon WHERE term_key = ?1 AND id != ?2 AND deleted = 1",
            params![key, id],
        )?;
        self.conn.execute(
            "UPDATE lexicon SET term = ?2, term_key = ?3, pinyin = ?4, updated_at = ?5 WHERE id = ?1",
            params![id, term, key, pinyin::display(&term), now_ms()],
        )?;
        Ok(())
    }

    /// 删除（打删除标记）。
    pub fn delete_term(&self, id: &str) -> Result<()> {
        self.conn.execute(
            "UPDATE lexicon SET deleted = 1, updated_at = ?2 WHERE id = ?1",
            params![id, now_ms()],
        )?;
        Ok(())
    }

    /// 删掉所有「从历史统计」的词和统计的中间结果（隐私：用户想清掉从历史学到的东西）。
    pub fn clear_history_terms(&self) -> Result<usize> {
        let n = self.conn.execute(
            "UPDATE lexicon SET deleted = 1, updated_at = ?1 WHERE source = 'history' AND deleted = 0",
            [now_ms()],
        )?;
        self.conn.execute("DELETE FROM history_terms", [])?;
        Ok(n)
    }

    pub fn list_terms(&self) -> Result<Vec<TermRow>> {
        let mut stmt = self.conn.prepare(
            "SELECT l.id, l.term, l.pinyin, l.source, l.weight, l.created_at, l.updated_at,
                    COALESCE(SUM(u.uses), 0), MAX(u.last_used_at)
             FROM lexicon l LEFT JOIN lexicon_usage u ON u.term_id = l.id
             WHERE l.deleted = 0
             GROUP BY l.id
             ORDER BY COALESCE(SUM(u.uses), 0) DESC, l.updated_at DESC",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(TermRow {
                id: r.get(0)?,
                term: r.get(1)?,
                pinyin: r.get(2)?,
                source: Source::from_code(&r.get::<_, String>(3)?),
                weight: r.get(4)?,
                created_at: r.get(5)?,
                updated_at: r.get(6)?,
                uses: r.get::<_, i64>(7)?.max(0) as u64,
                last_used_at: r.get(8)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// 这台设备上这些词各用了一次。
    pub fn bump_usage(&self, ids: &[String], at: i64) -> Result<()> {
        for id in ids {
            self.conn.execute(
                "INSERT INTO lexicon_usage (term_id, device_id, uses, last_used_at, updated_at)
                 VALUES (?1, ?2, 1, ?3, ?3)
                 ON CONFLICT(term_id, device_id) DO UPDATE SET
                    uses = uses + 1,
                    last_used_at = MAX(COALESCE(last_used_at, 0), excluded.last_used_at),
                    updated_at = excluded.updated_at",
                params![id, self.device, at],
            )?;
        }
        Ok(())
    }

    /// 导入时直接设置这台设备上的使用次数（取较大值，重复导入不会翻倍）。
    pub fn set_usage_at_least(&self, id: &str, uses: u64) -> Result<()> {
        if uses == 0 {
            return Ok(());
        }
        self.conn.execute(
            "INSERT INTO lexicon_usage (term_id, device_id, uses, last_used_at, updated_at)
             VALUES (?1, ?2, ?3, NULL, ?4)
             ON CONFLICT(term_id, device_id) DO UPDATE SET uses = MAX(uses, excluded.uses), updated_at = excluded.updated_at",
            params![id, self.device, uses as i64, now_ms()],
        )?;
        Ok(())
    }

    // -----------------------------------------------------------------------
    // 改正对
    // -----------------------------------------------------------------------

    /// 加一个改正对（「wrong 常被错识别成…」）。已有就把次数加上去。对词同时进词库（来源「改正」）。
    pub fn add_pair(
        &self,
        wrong: &str,
        right: &str,
        source: PairSource,
        confirmed: bool,
        count: u64,
        context: Option<&str>,
    ) -> Result<String> {
        let wrong = Self::validate_term(wrong)?;
        let right = Self::validate_term(right)?;
        let (wk, rk) = (match_key(&wrong), match_key(&right));
        if wk == rk {
            return Err(Error::Invalid("same"));
        }
        let now = now_ms();
        let existing: Option<String> = self
            .conn
            .query_row(
                "SELECT id FROM corrections WHERE wrong_key = ?1 AND right_key = ?2",
                params![wk, rk],
                |r| r.get(0),
            )
            .optional()?;
        let id = match existing {
            Some(id) => {
                self.conn.execute(
                    "UPDATE corrections SET deleted = 0, confirmed = MAX(confirmed, ?2), updated_at = ?3 WHERE id = ?1",
                    params![id, confirmed as i64, now],
                )?;
                id
            }
            None => {
                let id = new_id();
                self.conn.execute(
                    "INSERT INTO corrections (id, wrong, right, wrong_key, right_key, pinyin_key, source, confirmed, created_at, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?9)",
                    params![id, wrong, right, wk, rk, pinyin::display(&wrong), source.code(), confirmed as i64, now],
                )?;
                id
            }
        };
        self.add_pair_count(&id, count, context)?;
        self.add_term(&right, Source::Correction)?;
        Ok(id)
    }

    /// 这台设备上这个改正对又发生了 `n` 次，可附一条上下文样例。
    pub fn add_pair_count(&self, id: &str, n: u64, context: Option<&str>) -> Result<()> {
        self.bump_pair(id, n as i64, 0)?;
        self.add_example(id, context, false)?;
        Ok(())
    }

    /// 这台设备上这个改正对的次数、被否定次数各加多少（可以是负的，撤回时用；不会减到 0 以下）。
    pub fn bump_pair(&self, id: &str, count: i64, rejected: i64) -> Result<()> {
        if count == 0 && rejected == 0 {
            return Ok(());
        }
        self.conn.execute(
            "INSERT INTO correction_counts (pair_id, device_id, count, rejected, updated_at)
             VALUES (?1, ?2, MAX(?3, 0), MAX(?4, 0), ?5)
             ON CONFLICT(pair_id, device_id) DO UPDATE SET
                count = MAX(count + ?3, 0), rejected = MAX(rejected + ?4, 0), updated_at = ?5",
            params![id, self.device, count, rejected, now_ms()],
        )?;
        Ok(())
    }

    /// 加一条上下文样例（`negative`：被否定时的句子）。正例、反例各只留最近 [`MAX_EXAMPLES`] 条。
    /// 返回样例的 id（没加时为 `None`）。
    pub fn add_example(
        &self,
        pair_id: &str,
        context: Option<&str>,
        negative: bool,
    ) -> Result<Option<String>> {
        let Some(ctx) = context.map(str::trim).filter(|c| !c.is_empty()) else {
            return Ok(None);
        };
        let now = now_ms();
        let id = new_id();
        self.conn.execute(
            "INSERT INTO correction_examples (id, pair_id, context, created_at, updated_at, negative)
             VALUES (?1, ?2, ?3, ?4, ?4, ?5)",
            params![id, pair_id, ctx, now, negative as i64],
        )?;
        self.conn.execute(
            "UPDATE correction_examples SET deleted = 1, updated_at = ?3
             WHERE pair_id = ?1 AND deleted = 0 AND negative = ?4 AND id NOT IN (
                SELECT id FROM correction_examples WHERE pair_id = ?1 AND deleted = 0 AND negative = ?4
                ORDER BY created_at DESC, id DESC LIMIT ?2)",
            params![pair_id, MAX_EXAMPLES as i64, now, negative as i64],
        )?;
        Ok(Some(id))
    }

    /// 删掉（打删除标记）一条上下文样例。
    pub fn delete_example(&self, id: &str) -> Result<()> {
        self.conn.execute(
            "UPDATE correction_examples SET deleted = 1, updated_at = ?2 WHERE id = ?1 AND deleted = 0",
            params![id, now_ms()],
        )?;
        Ok(())
    }

    /// 按错词、对词（归一后比较）找改正对，删掉的也返回。
    pub fn pair_state(&self, wrong: &str, right: &str) -> Result<Option<PairState>> {
        let (wk, rk) = (match_key(&clean_term(wrong)), match_key(&clean_term(right)));
        Ok(self
            .conn
            .query_row(
                "SELECT c.id, c.deleted,
                    COALESCE((SELECT SUM(n.count) FROM correction_counts n WHERE n.pair_id = c.id), 0),
                    COALESCE((SELECT SUM(n.rejected) FROM correction_counts n WHERE n.pair_id = c.id), 0)
                 FROM corrections c WHERE c.wrong_key = ?1 AND c.right_key = ?2",
                params![wk, rk],
                |r| {
                    Ok(PairState {
                        id: r.get(0)?,
                        deleted: r.get::<_, i64>(1)? != 0,
                        count: r.get::<_, i64>(2)?.max(0) as u64,
                        rejected: r.get::<_, i64>(3)?.max(0) as u64,
                    })
                },
            )
            .optional()?)
    }

    /// 学习用：找到或新建一个「学到的」改正对（次数先不加）。用户删过的（有墓碑）不加回来，返回 `None`。
    /// `with_term`：对词同时进词库（学到的改正）；只有否定的改正对不加（对词其实是错的）。
    pub fn learned_pair(
        &self,
        wrong: &str,
        right: &str,
        with_term: bool,
    ) -> Result<Option<String>> {
        let wrong = Self::validate_term(wrong)?;
        let right = Self::validate_term(right)?;
        let (wk, rk) = (match_key(&wrong), match_key(&right));
        if wk == rk {
            return Err(Error::Invalid("same"));
        }
        let id = match self.pair_state(&wrong, &right)? {
            Some(p) if p.deleted => return Ok(None),
            Some(p) => p.id,
            None => {
                let id = new_id();
                let now = now_ms();
                self.conn.execute(
                    "INSERT INTO corrections (id, wrong, right, wrong_key, right_key, pinyin_key, source, confirmed, created_at, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'learned', 0, ?7, ?7)",
                    params![id, wrong, right, wk, rk, pinyin::display(&wrong), now],
                )?;
                id
            }
        };
        if with_term {
            self.add_term(&right, Source::Correction)?;
        }
        Ok(Some(id))
    }

    /// 停用 / 启用一个改正对。
    pub fn set_pair_disabled(&self, id: &str, disabled: bool) -> Result<()> {
        self.conn.execute(
            "UPDATE corrections SET disabled = ?2, updated_at = ?3 WHERE id = ?1",
            params![id, disabled as i64, now_ms()],
        )?;
        Ok(())
    }

    /// 词库里（没删的）这个写法的词条 id。
    pub fn term_id(&self, term: &str) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row(
                "SELECT id FROM lexicon WHERE term_key = ?1 AND deleted = 0",
                [match_key(&clean_term(term))],
                |r| r.get(0),
            )
            .optional()?)
    }

    /// 撤回一次使用（不会减到 0 以下）。
    pub fn unbump_usage(&self, id: &str) -> Result<()> {
        self.conn.execute(
            "UPDATE lexicon_usage SET uses = MAX(uses - 1, 0), updated_at = ?3 WHERE term_id = ?1 AND device_id = ?2",
            params![id, self.device, now_ms()],
        )?;
        Ok(())
    }

    // -----------------------------------------------------------------------
    // 学习的记账（本机）
    // -----------------------------------------------------------------------

    pub fn record_event(&self, entry: &str, kind: EventKind, target: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO learn_events (id, entry, kind, target, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![new_id(), entry, kind.code(), target, now_ms()],
        )?;
        Ok(())
    }

    /// 取出并删掉这条历史的全部记账。
    pub fn take_events(&self, entry: &str) -> Result<Vec<(EventKind, String)>> {
        let mut stmt = self.conn.prepare(
            "SELECT kind, target FROM learn_events WHERE entry = ?1 ORDER BY created_at, id",
        )?;
        let rows = stmt
            .query_map([entry], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        self.conn
            .execute("DELETE FROM learn_events WHERE entry = ?1", [entry])?;
        Ok(rows
            .into_iter()
            .filter_map(|(k, t)| EventKind::from_code(&k).map(|k| (k, t)))
            .collect())
    }

    // -----------------------------------------------------------------------
    // 被接受的联想（M3 工作包 2，本机）
    // -----------------------------------------------------------------------

    /// 记一条被接受的联想（只有接受的文字和应用标识，不记打字的上下文）。
    pub fn add_accepted(&self, text: &str, app: &str, at: i64) -> Result<()> {
        let text = text.trim();
        if text.is_empty() {
            return Ok(());
        }
        self.conn.execute(
            "INSERT INTO autocomplete_accepted (id, text, app, created_at) VALUES (?1, ?2, ?3, ?4)",
            params![new_id(), text, app, at],
        )?;
        Ok(())
    }

    /// rowid 大于 `after` 的被接受的联想，按先后。返回 `(rowid, 文字)`。
    pub fn accepted_since(&self, after: i64) -> Result<Vec<(i64, String)>> {
        let mut stmt = self.conn.prepare(
            "SELECT rowid, text FROM autocomplete_accepted WHERE rowid > ?1 ORDER BY rowid",
        )?;
        let rows = stmt
            .query_map([after], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    pub fn count_accepted(&self) -> Result<u64> {
        Ok(self
            .conn
            .query_row("SELECT COUNT(*) FROM autocomplete_accepted", [], |r| {
                r.get::<_, i64>(0)
            })? as u64)
    }

    /// 清空被接受的联想。返回删了几条。
    pub fn clear_accepted(&self) -> Result<usize> {
        Ok(self.conn.execute("DELETE FROM autocomplete_accepted", [])?)
    }

    /// 一组写操作放进一个事务（学习一条修改要改好几张表）。
    /// 在一个事务里做 `f`。事务一开始就拿写锁（`BEGIN IMMEDIATE`）：`f` 往往先读后写，延迟事务在读完、
    /// 要写时如果别的连接（同步引擎、iOS 上的另一个进程）已经提交过，SQLite 会直接报 `SQLITE_BUSY` 而不等待。
    pub fn transaction<T>(&self, f: impl FnOnce(&Self) -> Result<T>) -> Result<T> {
        let tx = Transaction::new_unchecked(&self.conn, TransactionBehavior::Immediate)?;
        let out = f(self)?;
        tx.commit()?;
        Ok(out)
    }

    pub fn update_pair(&self, id: &str, wrong: &str, right: &str, confirmed: bool) -> Result<()> {
        let wrong = Self::validate_term(wrong)?;
        let right = Self::validate_term(right)?;
        let (wk, rk) = (match_key(&wrong), match_key(&right));
        if wk == rk {
            return Err(Error::Invalid("same"));
        }
        let clash: Option<String> = self
            .conn
            .query_row(
                "SELECT id FROM corrections WHERE wrong_key = ?1 AND right_key = ?2 AND id != ?3",
                params![wk, rk, id],
                |r| r.get(0),
            )
            .optional()?;
        if clash.is_some() {
            return Err(Error::Invalid("duplicate"));
        }
        self.conn.execute(
            "UPDATE corrections SET wrong = ?2, right = ?3, wrong_key = ?4, right_key = ?5, pinyin_key = ?6,
                confirmed = ?7, updated_at = ?8 WHERE id = ?1",
            params![id, wrong, right, wk, rk, pinyin::display(&wrong), confirmed as i64, now_ms()],
        )?;
        self.add_term(&right, Source::Correction)?;
        Ok(())
    }

    pub fn delete_pair(&self, id: &str) -> Result<()> {
        self.conn.execute(
            "UPDATE corrections SET deleted = 1, updated_at = ?2 WHERE id = ?1",
            params![id, now_ms()],
        )?;
        Ok(())
    }

    /// 改正对列表（新改的在前）。学到的改正对撤回后次数、否定都是 0 的不列出（等于没学过）。
    pub fn list_pairs(&self) -> Result<Vec<PairRow>> {
        let mut stmt = self.conn.prepare(
            "SELECT c.id, c.wrong, c.right, c.pinyin_key, c.source, c.confirmed, c.created_at, c.updated_at,
                    COALESCE((SELECT SUM(n.count) FROM correction_counts n WHERE n.pair_id = c.id), 0),
                    COALESCE((SELECT SUM(n.rejected) FROM correction_counts n WHERE n.pair_id = c.id), 0),
                    c.disabled
             FROM corrections c WHERE c.deleted = 0 ORDER BY c.updated_at DESC",
        )?;
        let mut rows = stmt
            .query_map([], |r| {
                Ok(PairRow {
                    id: r.get(0)?,
                    wrong: r.get(1)?,
                    right: r.get(2)?,
                    pinyin: r.get(3)?,
                    source: PairSource::from_code(&r.get::<_, String>(4)?),
                    confirmed: r.get::<_, i64>(5)? != 0,
                    created_at: r.get(6)?,
                    updated_at: r.get(7)?,
                    count: r.get::<_, i64>(8)?.max(0) as u64,
                    rejected: r.get::<_, i64>(9)?.max(0) as u64,
                    disabled: r.get::<_, i64>(10)? != 0,
                    examples: Vec::new(),
                    counter_examples: Vec::new(),
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows.retain(|p| !(p.source == PairSource::Learned && p.count == 0 && p.rejected == 0));
        let mut ex = self.conn.prepare(
            "SELECT context, negative FROM correction_examples WHERE pair_id = ?1 AND deleted = 0
             ORDER BY created_at DESC, id DESC",
        )?;
        for row in &mut rows {
            for item in ex.query_map([&row.id], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)? != 0))
            })? {
                let (ctx, negative) = item?;
                if negative {
                    row.counter_examples.push(ctx);
                } else {
                    row.examples.push(ctx);
                }
            }
        }
        Ok(rows)
    }

    // -----------------------------------------------------------------------
    // 建索引的材料
    // -----------------------------------------------------------------------

    pub fn snapshot(&self) -> Result<Snapshot> {
        let terms = self
            .list_terms()?
            .into_iter()
            .map(|t| TermInfo {
                id: t.id,
                term: t.term,
                source: t.source,
                weight: t.weight,
                uses: t.uses,
                last_used_at: t.last_used_at,
                created_at: t.created_at,
            })
            .collect();
        let pairs = self
            .list_pairs()?
            .into_iter()
            .map(|p| PairInfo {
                id: p.id,
                wrong: p.wrong,
                right: p.right,
                count: p.count,
                confirmed: p.confirmed,
                source: p.source,
                rejected: p.rejected,
                disabled: p.disabled,
                examples: p.examples,
                counter_examples: p.counter_examples,
            })
            .collect();
        let topic = self.history_terms()?.into_iter().map(|h| h.term).collect();
        Ok(Snapshot {
            terms,
            pairs,
            topic,
        })
    }

    // -----------------------------------------------------------------------
    // 历史统计
    // -----------------------------------------------------------------------

    /// 把一批统计结果累加进去：`(归一后的写法, 显示的写法, 出现次数, 出现在几条输入里)`。
    pub fn merge_history_terms(&self, items: &[(String, String, u64, u64)], at: i64) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        {
            let mut stmt = tx.prepare(
                "INSERT INTO history_terms (term_key, term, count, docs, last_seen) VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(term_key) DO UPDATE SET count = count + excluded.count, docs = docs + excluded.docs,
                    last_seen = MAX(last_seen, excluded.last_seen)",
            )?;
            for (key, term, count, docs) in items {
                stmt.execute(params![key, term, *count as i64, *docs as i64, at])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn history_terms(&self) -> Result<Vec<HistoryTerm>> {
        let mut stmt = self
            .conn
            .prepare("SELECT term_key, term, count, docs, last_seen FROM history_terms")?;
        let rows = stmt.query_map([], |r| {
            Ok(HistoryTerm {
                key: r.get(0)?,
                term: r.get(1)?,
                count: r.get::<_, i64>(2)?.max(0) as u64,
                docs: r.get::<_, i64>(3)?.max(0) as u64,
                last_seen: r.get(4)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// 只留最常见的 `keep` 个统计结果，防止中间表无限长。
    pub fn prune_history_terms(&self, keep: usize) -> Result<()> {
        self.conn.execute(
            "DELETE FROM history_terms WHERE term_key NOT IN (
                SELECT term_key FROM history_terms ORDER BY docs DESC, last_seen DESC LIMIT ?1)",
            [keep as i64],
        )?;
        Ok(())
    }

    /// 这个写法有没有被用户删过（有墓碑）。
    pub fn is_tombstoned(&self, key: &str) -> Result<bool> {
        Ok(self
            .conn
            .query_row(
                "SELECT 1 FROM lexicon WHERE term_key = ?1 AND deleted = 1",
                [key],
                |_| Ok(()),
            )
            .optional()?
            .is_some())
    }

    /// 词库里有没有这个写法（没删的）。
    pub fn has_term(&self, key: &str) -> Result<bool> {
        Ok(self
            .conn
            .query_row(
                "SELECT 1 FROM lexicon WHERE term_key = ?1 AND deleted = 0",
                [key],
                |_| Ok(()),
            )
            .optional()?
            .is_some())
    }

    /// 词库里（没删的）有几个某个来源的词。
    pub fn count_by_source(&self, source: Source) -> Result<usize> {
        Ok(self.conn.query_row(
            "SELECT COUNT(*) FROM lexicon WHERE deleted = 0 AND source = ?1",
            [source.code()],
            |r| r.get::<_, i64>(0),
        )? as usize)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepted_suggestions() {
        let s = Store::open_in_memory().unwrap();
        s.add_accepted("审阅，如有问题，请指正。", "com.apple.mail", 1)
            .unwrap();
        s.add_accepted("  ", "com.apple.mail", 2).unwrap();
        s.add_accepted("方便吗？", "", 3).unwrap();
        assert_eq!(s.count_accepted().unwrap(), 2);
        let all = s.accepted_since(0).unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!(all[1].1, "方便吗？");
        assert_eq!(s.accepted_since(all[0].0).unwrap().len(), 1);
        assert_eq!(s.clear_accepted().unwrap(), 2);
        assert_eq!(s.count_accepted().unwrap(), 0);
    }

    #[test]
    fn terms_are_unique_by_key_and_upgrade_to_manual() {
        let s = Store::open_in_memory().unwrap();
        let a = s.add_term("GPU 服务器", Source::History).unwrap().unwrap();
        let b = s.add_term("gpu服务器", Source::Manual).unwrap().unwrap();
        assert_eq!(a, b);
        let rows = s.list_terms().unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].source, Source::Manual);
        assert_eq!(rows[0].pinyin, "gpu fu wu qi");
        assert!(matches!(
            s.add_term("  ", Source::Manual),
            Err(Error::Invalid("empty"))
        ));
    }

    #[test]
    fn deleted_history_terms_stay_deleted() {
        let s = Store::open_in_memory().unwrap();
        let id = s.add_term("向量库", Source::History).unwrap().unwrap();
        s.delete_term(&id).unwrap();
        assert!(s.list_terms().unwrap().is_empty());
        assert_eq!(s.add_term("向量库", Source::History).unwrap(), None);
        assert!(s.is_tombstoned("向量库").unwrap());
        // 用户自己又加：恢复
        assert_eq!(s.add_term("向量库", Source::Manual).unwrap(), Some(id));
        assert_eq!(s.list_terms().unwrap().len(), 1);
    }

    #[test]
    fn usage_is_counted_per_device_and_summed() {
        let s = Store::open_in_memory().unwrap();
        let id = s.add_term("会话", Source::Manual).unwrap().unwrap();
        s.bump_usage(std::slice::from_ref(&id), 10).unwrap();
        s.bump_usage(std::slice::from_ref(&id), 20).unwrap();
        // 模拟另一台设备同步过来的计数
        s.conn
            .execute(
                "INSERT INTO lexicon_usage VALUES (?1, 'other-device', 5, 30, 30)",
                [&id],
            )
            .unwrap();
        let t = &s.list_terms().unwrap()[0];
        assert_eq!(t.uses, 7);
        assert_eq!(t.last_used_at, Some(30));
    }

    #[test]
    fn pairs_accumulate_and_bring_the_right_word_in() {
        let s = Store::open_in_memory().unwrap();
        let a = s
            .add_pair(
                "会画",
                "会话",
                PairSource::Manual,
                false,
                1,
                Some("这个会画太长了"),
            )
            .unwrap();
        let b = s
            .add_pair("会画", "会话", PairSource::Import, false, 2, None)
            .unwrap();
        assert_eq!(a, b);
        let p = &s.list_pairs().unwrap()[0];
        assert_eq!(p.count, 3);
        assert_eq!(p.examples, vec!["这个会画太长了"]);
        assert_eq!(p.pinyin, "hui hua");
        assert_eq!(s.list_terms().unwrap()[0].source, Source::Correction);
        assert!(matches!(
            s.add_pair("会话", "会话", PairSource::Manual, false, 1, None),
            Err(Error::Invalid("same"))
        ));
        for i in 0..10 {
            s.add_pair_count(&a, 0, Some(&format!("例子{i}"))).unwrap();
        }
        assert_eq!(s.list_pairs().unwrap()[0].examples.len(), MAX_EXAMPLES);
        s.delete_pair(&a).unwrap();
        assert!(s.list_pairs().unwrap().is_empty());
    }

    #[test]
    fn reopening_keeps_the_device_id() {
        let dir = std::env::temp_dir().join(format!("spext-lexicon-{}", new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("spext.db");
        let d1 = Store::open(&path).unwrap().device_id().to_string();
        let d2 = Store::open(&path).unwrap().device_id().to_string();
        assert_eq!(d1, d2);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn history_terms_accumulate() {
        let s = Store::open_in_memory().unwrap();
        s.merge_history_terms(&[("向量库".into(), "向量库".into(), 2, 1)], 1)
            .unwrap();
        s.merge_history_terms(&[("向量库".into(), "向量库".into(), 1, 1)], 2)
            .unwrap();
        let h = &s.history_terms().unwrap()[0];
        assert_eq!((h.count, h.docs, h.last_seen), (3, 2, 2));
    }
}
