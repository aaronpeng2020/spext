//! 个人词库（`spext.db`，表结构、迁移和桌面端完全一样，同步适配器直接用）。
//!
//! [`Lexicon`] 包一个 `spext_core::lexicon::Store`：
//!
//! - 连接**懒打开**：构造时打开一次（迁移、报错），`close()` 释放，下次调用自动重开。iOS 挂起前要调
//!   `close()`（共享容器里的库在挂起时持有锁会被系统杀掉，见 docs/m6.md）。
//! - 词库索引（同音候选、直接替换、热词用）**第一次要用时**才建，建索引会载入 jieba 词典（进程里只载一次）。
//!   别的进程（主应用 / 键盘）改了库，`PRAGMA data_version` 会变，下次用时自动重建；自己改了也重建。
//! - 所有方法都会阻塞（SQLite），可以从任意线程调（内部一把锁）。

use crate::correction::Hint;
use crate::history::HistoryStore;
use spext_core::lexicon::{
    self, harvest, index::MAX_HINTS, io, learn, store::Error as StoreError, LexiconIndex,
    PairSource, Source, Store,
};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};

/// 词库操作失败。
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Error)]
pub enum LexiconError {
    /// 输入不合法，`code` 给界面翻译：`empty`（空词）、`too_long`（超过 32 个字）、`same`（错词和对词一样）……
    Invalid { code: String },
    /// 数据库出错（打不开、被别的进程锁太久、磁盘满……）
    Db { message: String },
}

impl std::fmt::Display for LexiconError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Invalid { code } => write!(f, "invalid input: {code}"),
            Self::Db { message } => write!(f, "lexicon database error: {message}"),
        }
    }
}

impl std::error::Error for LexiconError {}

impl From<StoreError> for LexiconError {
    fn from(e: StoreError) -> Self {
        match e {
            StoreError::Invalid(code) => Self::Invalid { code: code.into() },
            StoreError::Db(e) => Self::Db {
                message: e.to_string(),
            },
        }
    }
}

impl From<rusqlite::Error> for LexiconError {
    fn from(e: rusqlite::Error) -> Self {
        Self::Db {
            message: e.to_string(),
        }
    }
}

type Result<T> = std::result::Result<T, LexiconError>;

/// 一个词条。
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct LexiconTerm {
    pub id: String,
    pub term: String,
    /// 带声调的拼音（界面显示）
    pub pinyin: String,
    /// `manual` / `history` / `correction` / `import`
    pub source: String,
    /// 各设备使用次数之和
    pub uses: u64,
    pub last_used_at: Option<i64>,
    pub created_at: i64,
}

/// 一个改正对。
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct LexiconPair {
    pub id: String,
    pub wrong: String,
    pub right: String,
    pub pinyin: String,
    /// `manual` / `import` / `learned`
    pub source: String,
    pub confirmed: bool,
    pub count: u64,
    /// 被否定的次数（系统换了以后用户又改回去、或用了「粘贴原文」）
    pub rejected: u64,
    pub disabled: bool,
    /// 改对时的句子，新的在前
    pub examples: Vec<String>,
    /// 被否定时的句子，新的在前
    pub counter_examples: Vec<String>,
    /// 满足直接替换的条件（要建索引，`list_pairs(with_status: true)` 时才算）
    pub auto_replace: bool,
    /// `replace` 直接替换 / `hint` 只提示 / `contested` 有争议 / `blocked` 不再提示
    pub status: String,
}

/// 规则层直接替换了哪些。
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct WordPair {
    pub wrong: String,
    pub right: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ReplaceResult {
    pub text: String,
    pub replaced: Vec<WordPair>,
}

/// 从一次修改学到了什么。
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct LearnReport {
    /// `unchanged` / `punctuation_only` / `rewrite` / `edited`
    pub outcome: String,
    /// 记了一次「错 → 对」的
    pub learned: Vec<WordPair>,
    /// 否定了一次「错 → 对」的
    pub rejected: Vec<WordPair>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ImportResult {
    pub terms: u64,
    pub corrections: u64,
    pub skipped: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct IngestResult {
    /// 统计了几条历史
    pub scanned: u64,
    /// 新加了几个词
    pub added: u64,
}

/// 历史统计的水位线（和桌面端同一个 meta 键；`spext.db` 每台设备一份，不同步）。
const WATERMARK_KEY: &str = "history_watermark";

struct Cached {
    version: i64,
    index: Arc<LexiconIndex>,
}

struct Inner {
    store: Option<Store>,
    index: Option<Cached>,
}

/// 个人词库。见模块说明。
#[derive(uniffi::Object)]
pub struct Lexicon {
    path: PathBuf,
    inner: Mutex<Inner>,
}

fn pair_status_code(p: &lexicon::store::PairRow) -> &'static str {
    let info = lexicon::PairInfo {
        count: p.count,
        rejected: p.rejected,
        confirmed: p.confirmed,
        disabled: p.disabled,
        ..Default::default()
    };
    match lexicon::pair_status(&info) {
        lexicon::PairStatus::Replace => "replace",
        lexicon::PairStatus::Hint => "hint",
        lexicon::PairStatus::Contested => "contested",
        lexicon::PairStatus::Blocked => "blocked",
    }
}

fn pairs(v: Vec<(String, String)>) -> Vec<WordPair> {
    v.into_iter()
        .map(|(wrong, right)| WordPair { wrong, right })
        .collect()
}

impl Lexicon {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        // 另一个线程在持锁时 panic 了：数据在 SQLite 里，锁里只有连接和缓存，接着用
        self.inner.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn open_store(&self, g: &mut Inner) -> Result<()> {
        if g.store.is_none() {
            g.store = Some(Store::open(&self.path)?);
            // 重开后 data_version 从头算，缓存的索引对不上了
            g.index = None;
        }
        Ok(())
    }

    /// 读操作：在打开的连接上做 `f`。
    fn read<T>(&self, f: impl FnOnce(&Store) -> lexicon::store::Result<T>) -> Result<T> {
        let mut g = self.lock();
        self.open_store(&mut g)?;
        match g.store.as_ref() {
            Some(s) => Ok(f(s)?),
            None => Err(LexiconError::Db {
                message: "not open".into(),
            }),
        }
    }

    /// 写操作：做完丢掉索引（自己的改动不会改变 data_version）。
    fn write<T>(&self, f: impl FnOnce(&Store) -> lexicon::store::Result<T>) -> Result<T> {
        let mut g = self.lock();
        self.open_store(&mut g)?;
        let out = match g.store.as_ref() {
            Some(s) => f(s)?,
            None => {
                return Err(LexiconError::Db {
                    message: "not open".into(),
                })
            }
        };
        g.index = None;
        Ok(out)
    }

    /// 当前索引：没有、或者库被别的连接改过，就从库里重建（会载入 jieba 词典）。
    fn index(&self) -> Result<Arc<LexiconIndex>> {
        let mut g = self.lock();
        self.open_store(&mut g)?;
        let Some(store) = g.store.as_ref() else {
            return Err(LexiconError::Db {
                message: "not open".into(),
            });
        };
        let version = store.data_version()?;
        if let Some(c) = &g.index {
            if c.version == version {
                return Ok(c.index.clone());
            }
        }
        let snapshot = store.snapshot()?;
        let index = Arc::new(LexiconIndex::build(&snapshot));
        g.index = Some(Cached {
            version,
            index: index.clone(),
        });
        Ok(index)
    }

    /// 词库里全部词的写法（联想的检索用）。
    pub(crate) fn term_texts(&self) -> Result<Vec<String>> {
        Ok(self
            .read(|s| s.list_terms())?
            .into_iter()
            .map(|t| t.term)
            .collect())
    }
}

#[uniffi::export]
impl Lexicon {
    /// 打开（没有就建）词库文件并迁移到最新的表结构。WAL 模式、busy timeout 2 秒。
    #[uniffi::constructor]
    pub fn open(path: String) -> Result<Arc<Self>> {
        let me = Self {
            path: PathBuf::from(path),
            inner: Mutex::new(Inner {
                store: None,
                index: None,
            }),
        };
        {
            let mut g = me.lock();
            me.open_store(&mut g)?;
        }
        Ok(Arc::new(me))
    }

    /// 释放数据库连接和索引（iOS 进入后台、键盘消失时调）。之后的调用会自动重开。
    pub fn close(&self) {
        let mut g = self.lock();
        g.store = None;
        g.index = None;
    }

    /// 连接现在开着没有。
    pub fn is_open(&self) -> bool {
        self.lock().store.is_some()
    }

    /// 索引建好了没有（键盘里看内存用）。
    pub fn is_index_loaded(&self) -> bool {
        self.lock().index.is_some()
    }

    /// 这台设备在词库里的 id（计数按设备分别记）。
    pub fn device_id(&self) -> Result<String> {
        self.read(|s| Ok(s.device_id().to_string()))
    }

    /// 现在就建索引（会载入词典）。主应用启动后可以在后台调，第一句话不用等。
    pub fn preload(&self) -> Result<()> {
        self.index().map(|_| ())
    }

    // ---- 词条 ----

    /// 手动加一个词，返回 id（已有就返回已有的）。
    pub fn add_term(&self, term: String) -> Result<Option<String>> {
        self.write(|s| s.add_term(&term, Source::Manual))
    }

    pub fn update_term(&self, id: String, term: String) -> Result<()> {
        self.write(|s| s.update_term(&id, &term))
    }

    pub fn delete_term(&self, id: String) -> Result<()> {
        self.write(|s| s.delete_term(&id))
    }

    pub fn list_terms(&self) -> Result<Vec<LexiconTerm>> {
        Ok(self
            .read(|s| s.list_terms())?
            .into_iter()
            .map(|t| LexiconTerm {
                id: t.id,
                term: t.term,
                pinyin: t.pinyin,
                source: t.source.code().into(),
                uses: t.uses,
                last_used_at: t.last_used_at,
                created_at: t.created_at,
            })
            .collect())
    }

    // ---- 改正对 ----

    /// 手动加一个改正对（「wrong 常被错识别成 right」），返回 id。对词同时进词库。
    pub fn add_pair(&self, wrong: String, right: String, confirmed: bool) -> Result<String> {
        self.write(|s| s.add_pair(&wrong, &right, PairSource::Manual, confirmed, 1, None))
    }

    pub fn update_pair(
        &self,
        id: String,
        wrong: String,
        right: String,
        confirmed: bool,
    ) -> Result<()> {
        self.write(|s| s.update_pair(&id, &wrong, &right, confirmed))
    }

    pub fn set_pair_disabled(&self, id: String, disabled: bool) -> Result<()> {
        self.write(|s| s.set_pair_disabled(&id, disabled))
    }

    pub fn delete_pair(&self, id: String) -> Result<()> {
        self.write(|s| s.delete_pair(&id))
    }

    /// 全部改正对。`with_status`：同时算「能不能直接替换」（要建索引、载入词典；词库页用，键盘里不要）。
    pub fn list_pairs(&self, with_status: bool) -> Result<Vec<LexiconPair>> {
        let rows = self.read(|s| s.list_pairs())?;
        let idx = if with_status {
            Some(self.index()?)
        } else {
            None
        };
        Ok(rows
            .into_iter()
            .map(|p| LexiconPair {
                auto_replace: idx.as_ref().is_some_and(|i| i.is_promoted(&p.id)),
                status: pair_status_code(&p).into(),
                id: p.id,
                wrong: p.wrong,
                right: p.right,
                pinyin: p.pinyin,
                source: p.source.code().into(),
                confirmed: p.confirmed,
                count: p.count,
                rejected: p.rejected,
                disabled: p.disabled,
                examples: p.examples,
                counter_examples: p.counter_examples,
            })
            .collect())
    }

    // ---- 流水线（要索引） ----

    /// 规则层之后的直接替换（只用满足保守条件的改正对）。
    pub fn apply_replacements(&self, text: String) -> Result<ReplaceResult> {
        let (text, applied) = self.index()?.apply_replacements(&text);
        Ok(ReplaceResult {
            text,
            replaced: applied
                .into_iter()
                .map(|r| WordPair {
                    wrong: r.wrong,
                    right: r.right,
                })
                .collect(),
        })
    }

    /// 校正提示词里的同音候选（最多 5 条），交给 `buildCorrectionRequest`。
    pub fn hints(&self, rule_text: String) -> Result<Vec<Hint>> {
        Ok(self
            .index()?
            .candidates(&rule_text, MAX_HINTS)
            .into_iter()
            .map(Hint::from)
            .collect())
    }

    /// 识别时的热词（支持热词的模型用）：从词库挑，`exclude` 里已有的不重复。
    pub fn hotwords(&self, limit: u32, exclude: Vec<String>) -> Result<Vec<String>> {
        Ok(self
            .index()?
            .hotwords(limit as usize, lexicon::now_ms(), &exclude))
    }

    /// 翻译时要原样保留的词库术语（不含汉字的、出现在原文里的）。
    pub fn latin_terms_in(&self, text: String) -> Result<Vec<String>> {
        Ok(self.index()?.latin_terms_in(&text))
    }

    // ---- 学习 ----

    /// 用户把一条历史（`entry`，即 `HistoryEntry.fileName`）的输出 `output` 改成了 `user`；`rules` 是规则层结果。
    /// 这条以前学过的先撤回再重新学。翻译过的条目不要调（改的是译文，和识别错字无关）。
    pub fn learn_from_edit(
        &self,
        entry: String,
        rules: String,
        output: String,
        user: String,
    ) -> Result<LearnReport> {
        let (outcome, report) = self.write(|s| {
            let analysis = learn::analyze_in(s, &rules, &output, &user)?;
            let report = learn::apply(s, &entry, &analysis)?;
            Ok((analysis.outcome, report))
        })?;
        Ok(LearnReport {
            outcome: outcome.code().into(),
            learned: pairs(report.learned),
            rejected: pairs(report.rejected),
        })
    }

    /// 否定：用户用了「粘贴原文」，把校正后的 `output` 换回了规则层结果 `rules`（等于把输出改回原文的一次学习）。
    pub fn reject_correction(
        &self,
        entry: String,
        rules: String,
        output: String,
    ) -> Result<LearnReport> {
        self.learn_from_edit(entry, rules.clone(), output, rules)
    }

    /// 撤回从这条历史学到的一切（用户把改后的文本改回了输出、或删了这条历史）。
    pub fn forget(&self, entry: String) -> Result<()> {
        self.write(|s| learn::forget(s, &entry))
    }

    /// 统计历史里比上次新的记录，把反复出现的词和短语整理进词库（和桌面端每次听写后做的一样）。
    /// 会载入词典；主应用在后台调，键盘不调。
    pub fn ingest_history(&self, history: Arc<HistoryStore>) -> Result<IngestResult> {
        let watermark: i64 = self
            .read(|s| s.meta(WATERMARK_KEY))?
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        let rows = history
            .texts_since(watermark)
            .map_err(|e| LexiconError::Db {
                message: e.to_string(),
            })?;
        let Some(last) = rows.last().map(|r| r.id) else {
            return Ok(IngestResult {
                scanned: 0,
                added: 0,
            });
        };
        let index = self.index()?;
        let texts: Vec<String> = rows.into_iter().map(|r| r.text).collect();
        // 和桌面端一样分几步写（每步各自是短事务）；中途失败下次从水位线重来，统计是累加的，最多多算一次
        let added = self.write(|s| {
            harvest::ingest(s, &index, &texts, lexicon::now_ms())?;
            let added = harvest::promote(s)?;
            s.set_meta(WATERMARK_KEY, &last.to_string())?;
            Ok(added)
        })?;
        Ok(IngestResult {
            scanned: texts.len() as u64,
            added: added as u64,
        })
    }

    // ---- 被接受的联想 ----

    /// 记一条被接受的联想（同步到别的设备，联想的个人化检索用）。
    pub fn record_accepted(&self, text: String, app: String) -> Result<()> {
        self.write(|s| s.add_accepted(&text, &app, lexicon::now_ms()))
    }

    // ---- 导入导出 ----

    /// 导出成 JSON（和桌面端的导出格式一样）。
    pub fn export_json(&self) -> Result<String> {
        self.read(io::export_json)
    }

    /// 导入（JSON 或每行一个词 / `错词 => 对词` 的文本）。
    pub fn import(&self, content: String) -> Result<ImportResult> {
        let s = self.write(|s| io::import(s, &content))?;
        Ok(ImportResult {
            terms: s.terms as u64,
            corrections: s.corrections as u64,
            skipped: s.skipped as u64,
        })
    }
}
