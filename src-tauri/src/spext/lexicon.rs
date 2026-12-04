//! 个人词库接进桌面端（M2 工作包 1，设计见 docs/m2.md）。逻辑在 `spext_core::lexicon`，这里只做：
//!
//! - 打开 `spext.db`（应用数据目录下，和 Handy 的 `history.db` 并列），维护内存里的索引；
//! - 流水线里的三处：识别时的热词（[`vocabulary`]，`managers/transcription.rs` 的 `run_setup` 调用）、
//!   规则层之后的直接替换（[`replace`]，`spext::correction::apply_rules` 调用）、
//!   校正提示词里的同音候选（[`hints`]，`spext::correction::process` 调用）；
//! - 每次保存历史后在后台统计新的输入（[`after_dictation`]，`spext::history::record` 调用）；
//! - 设置页的命令。
//!
//! Handy 的「自定义词」不搬进来：运行时当作手动添加的词并入索引（见 docs/m2.md「和 Handy 自定义词的关系」）。

use crate::settings::AppSettings;
use log::{debug, info, warn};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use specta::Type;
use spext_core::lexicon::{
    self, dict, harvest, io, LexiconIndex, PairSource, Snapshot, Source, Store,
};
use spext_core::prompt::PromptContext;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::Duration;
use tauri::AppHandle;

const STORE_KEY: &str = "spext_lexicon";
const WATERMARK_KEY: &str = "history_watermark";
/// 被接受的联想统计到哪了（`autocomplete_accepted` 的 rowid）
const ACCEPTED_WATERMARK_KEY: &str = "autocomplete_accepted_watermark";

/// 热词最多从词库挑几个（Handy 的自定义词另算，照 Handy 原来的行为全部传）。
/// 实测（docs/m2.md「热词实测」，ASCEND 200 条，Qwen3-ASR 1.7B）：10～40 个时专有词命中都 +6、误插不变；
/// 80 个时命中只 +4、整体错误率反而升、耗时 +7%。取 20。
pub const HOTWORD_LIMIT: usize = 20;

/// 小模型不加词库热词：同一实测里 Qwen3-ASR 0.6B 在每种词数下都有 1～2 条把词表念出来
/// （应用会丢掉这种结果，等于这句话没了），误插也多，整体错误率多数反而升。
fn small_model(model: &str) -> bool {
    let m = model.to_ascii_lowercase();
    m.contains("qwen3-asr") && m.contains("0.6b")
}

/// 词库的设置（存在 Handy 设置文件的独立键 `spext_lexicon` 下）。
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Type)]
#[serde(default)]
pub struct LexiconSettings {
    /// 从历史输入里自动统计常用词
    pub learn_from_history: bool,
    /// 识别时把词库里的词当热词传给模型（只对支持热词的模型）
    pub hotwords: bool,
    /// 满足条件的改正对在规则层直接替换
    pub auto_replace: bool,
    /// 从用户的修改里学习（历史面板编辑、「修正上一句」、「粘贴原文」，工作包 2）。关掉后修改照样保存，只是不学
    pub learn_from_edits: bool,
}

impl Default for LexiconSettings {
    fn default() -> Self {
        Self {
            learn_from_history: true,
            hotwords: true,
            auto_replace: true,
            learn_from_edits: true,
        }
    }
}

struct State {
    store: Mutex<Store>,
    history_db: PathBuf,
    settings: RwLock<LexiconSettings>,
    /// 当前索引和建它时用的 Handy 自定义词
    index: RwLock<(Arc<LexiconIndex>, Vec<String>)>,
    /// 后台统计只跑一个
    ingesting: Mutex<()>,
}

static STATE: OnceLock<State> = OnceLock::new();

fn state() -> Option<&'static State> {
    STATE.get()
}

/// 启动时调用（`lib.rs` 的 `initialize_core_logic`）：打开数据库、建索引、在后台载入词典、统计积压的历史。
pub fn init(app: &AppHandle) {
    let Ok(dir) = crate::portable::app_data_dir(app) else {
        warn!("Lexicon: no app data dir");
        return;
    };
    let store = match Store::open(&dir.join("spext.db")) {
        Ok(s) => s,
        Err(e) => {
            warn!("Lexicon: failed to open spext.db: {e}");
            return;
        }
    };
    let settings = load_settings(app);
    let custom = crate::settings::get_settings(app).custom_words;
    let index = build_index(&store, &custom);
    let _ = STATE.set(State {
        store: Mutex::new(store),
        history_db: dir.join("history.db"),
        settings: RwLock::new(settings),
        index: RwLock::new((Arc::new(index), custom)),
        ingesting: Mutex::new(()),
    });
    std::thread::spawn(|| {
        // 词典约 20 毫秒载入；先载好，第一句话不用等
        let _ = dict::get();
        if current_settings().learn_from_history {
            if let Err(e) = ingest_new_history() {
                warn!("Lexicon: initial history scan failed: {e}");
            }
        }
    });
}

fn build_index(store: &Store, custom_words: &[String]) -> LexiconIndex {
    let snapshot = store.snapshot().unwrap_or_else(|e| {
        warn!("Lexicon: failed to read the lexicon: {e}");
        Snapshot::default()
    });
    LexiconIndex::build(&snapshot.with_custom_words(custom_words))
}

fn rebuild(state: &State) {
    let custom = state.index.read().map(|g| g.1.clone()).unwrap_or_default();
    let idx = {
        let Ok(store) = state.store.lock() else {
            return;
        };
        build_index(&store, &custom)
    };
    if let Ok(mut g) = state.index.write() {
        *g = (Arc::new(idx), custom);
    }
}

/// 当前索引。Handy 的自定义词改过了就先重建。
fn index_for(settings: &AppSettings) -> Option<Arc<LexiconIndex>> {
    let state = state()?;
    {
        let g = state.index.read().ok()?;
        if g.1 == settings.custom_words {
            return Some(g.0.clone());
        }
    }
    let idx = {
        let store = state.store.lock().ok()?;
        build_index(&store, &settings.custom_words)
    };
    let idx = Arc::new(idx);
    if let Ok(mut g) = state.index.write() {
        *g = (idx.clone(), settings.custom_words.clone());
    }
    Some(idx)
}

pub(super) fn current_settings() -> LexiconSettings {
    state()
        .and_then(|s| s.settings.read().ok().map(|g| g.clone()))
        .unwrap_or_default()
}

fn load_settings(app: &AppHandle) -> LexiconSettings {
    super::settings_store(app)
        .ok()
        .and_then(|s| s.get(STORE_KEY))
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default()
}

// ---------------------------------------------------------------------------
// 流水线
// ---------------------------------------------------------------------------

/// 识别时的热词：Handy 给的（自定义词）之后，追加从词库挑的词。模型不支持热词时原样返回。
pub fn vocabulary(supports: bool, handy: Vec<String>, settings: &AppSettings) -> Vec<String> {
    if !supports || !current_settings().hotwords || small_model(&settings.selected_model) {
        return handy;
    }
    let Some(idx) = index_for(settings) else {
        return handy;
    };
    let extra = idx.hotwords(HOTWORD_LIMIT, lexicon::now_ms(), &handy);
    if extra.is_empty() {
        return handy;
    }
    debug!("Lexicon hotwords: {} from the lexicon", extra.len());
    handy.into_iter().chain(extra).collect()
}

/// 规则层之后的直接替换（只用满足保守条件的改正对）。
pub fn replace(text: &str, settings: &AppSettings) -> String {
    if !current_settings().auto_replace {
        return text.to_string();
    }
    let Some(idx) = index_for(settings) else {
        return text.to_string();
    };
    let (out, applied) = idx.apply_replacements(text);
    if !applied.is_empty() {
        info!(
            "Lexicon replaced {} word(s) by confirmed corrections",
            applied.len()
        );
    }
    out
}

/// 校正提示词里的同音候选。
pub fn hints(rule_text: &str, settings: &AppSettings) -> PromptContext {
    let Some(idx) = index_for(settings) else {
        return PromptContext::default();
    };
    let hints = idx.candidates(rule_text, lexicon::index::MAX_HINTS);
    if !hints.is_empty() {
        debug!("Lexicon hints: {}", hints.len());
    }
    PromptContext { hints }
}

/// 翻译时要原样保留的词库术语（不含汉字的，出现在原文里的；M4）。
pub fn latin_terms(text: &str, settings: &AppSettings) -> Vec<String> {
    index_for(settings)
        .map(|idx| idx.latin_terms_in(text))
        .unwrap_or_default()
}

/// 同步（M5）合并进别的设备的词库改动后：重建索引。
pub fn reload() {
    if let Some(state) = state() {
        rebuild(state);
    }
}

/// 同步（M5）合并进别的设备的历史后：在后台统计新的历史（和每次听写后一样）。
pub fn after_sync() {
    if state().is_none() || !current_settings().learn_from_history {
        return;
    }
    std::thread::spawn(|| {
        if let Err(e) = ingest_new_history() {
            warn!("Lexicon: history scan after sync failed: {e}");
        }
    });
}

/// 保存一条历史后调用：过几秒（等 Handy 把这条写进历史表）在后台统计新的输入。
pub fn after_dictation() {
    if state().is_none() || !current_settings().learn_from_history {
        return;
    }
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(3));
        if let Err(e) = ingest_new_history() {
            warn!("Lexicon: history scan failed: {e}");
        }
    });
}

/// 统计 Handy 历史表里比水位线新的记录，整理进词库，重建索引。返回 `(统计了几条, 新加了几个词)`。
fn ingest_new_history() -> Result<(usize, usize), String> {
    let state = state().ok_or("lexicon not initialized")?;
    let _one = state.ingesting.lock().map_err(|e| e.to_string())?;
    let watermark: i64 = {
        let store = state.store.lock().map_err(|e| e.to_string())?;
        store
            .meta(WATERMARK_KEY)
            .map_err(|e| e.to_string())?
            .and_then(|v| v.parse().ok())
            .unwrap_or(0)
    };
    let rows = read_history_since(&state.history_db, watermark).map_err(|e| e.to_string())?;
    let mut added = 0;
    if !rows.is_empty() {
        let index = state.index.read().map_err(|e| e.to_string())?.0.clone();
        let last = rows.last().map(|r| r.0).unwrap_or(watermark);
        let texts: Vec<String> = rows.into_iter().map(|r| r.1).collect();
        let store = state.store.lock().map_err(|e| e.to_string())?;
        harvest::ingest(&store, &index, &texts, lexicon::now_ms()).map_err(|e| e.to_string())?;
        added = harvest::promote(&store).map_err(|e| e.to_string())?;
        store
            .set_meta(WATERMARK_KEY, &last.to_string())
            .map_err(|e| e.to_string())?;
        info!(
            "Lexicon: scanned {} history entries, added {added} term(s)",
            texts.len()
        );
        drop(store);
        rebuild(state);
        return Ok((texts.len(), added));
    }
    Ok((0, added))
}

// ---------------------------------------------------------------------------
// 被接受的联想（M3 工作包 2）：只记接受的文字，进词库统计和联想的个人化检索
// ---------------------------------------------------------------------------

/// 记一条被接受的联想；开着「从历史学习」时顺便统计进词库。
pub fn record_accepted(text: &str, app: &str) -> Result<(), String> {
    with_store(|s| s.add_accepted(text, app, lexicon::now_ms()))?;
    if current_settings().learn_from_history {
        ingest_accepted()?;
    }
    Ok(())
}

pub fn accepted_since(after: i64) -> Result<Vec<(i64, String)>, String> {
    with_store(|s| s.accepted_since(after))
}

pub fn accepted_count() -> u32 {
    with_store(|s| s.count_accepted()).unwrap_or(0) as u32
}

/// 清空被接受的联想。已经统计进词库的词留着（和「清空历史」一样，词库里的词要在词库页删）。
pub fn clear_accepted() -> Result<u32, String> {
    // rowid 删光后会从头再用：水位线一起归零
    with_store(|s| {
        let n = s.clear_accepted()?;
        s.set_meta(ACCEPTED_WATERMARK_KEY, "0")?;
        Ok(n as u32)
    })
}

fn ingest_accepted() -> Result<(), String> {
    let state = state().ok_or("lexicon not initialized")?;
    let _one = state.ingesting.lock().map_err(|e| e.to_string())?;
    let index = state.index.read().map_err(|e| e.to_string())?.0.clone();
    let added = {
        let store = state.store.lock().map_err(|e| e.to_string())?;
        let mark: i64 = store
            .meta(ACCEPTED_WATERMARK_KEY)
            .map_err(|e| e.to_string())?
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        let rows = store.accepted_since(mark).map_err(|e| e.to_string())?;
        let Some(last) = rows.last().map(|r| r.0) else {
            return Ok(());
        };
        let texts: Vec<String> = rows.into_iter().map(|r| r.1).collect();
        harvest::ingest(&store, &index, &texts, lexicon::now_ms()).map_err(|e| e.to_string())?;
        let added = harvest::promote(&store).map_err(|e| e.to_string())?;
        store
            .set_meta(ACCEPTED_WATERMARK_KEY, &last.to_string())
            .map_err(|e| e.to_string())?;
        added
    };
    if added > 0 {
        rebuild(state);
    }
    Ok(())
}

/// Handy 历史表里 id 大于 `after` 的记录：有后处理结果用后处理结果（用户最终拿到的），没有用识别原文。
fn read_history_since(db: &std::path::Path, after: i64) -> rusqlite::Result<Vec<(i64, String)>> {
    if !db.exists() {
        return Ok(Vec::new());
    }
    let conn = Connection::open_with_flags(db, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    conn.busy_timeout(Duration::from_secs(2))?;
    // 翻译过的（M4）用原文：译文不是说话人的用词
    let has_translations: bool = conn
        .query_row(
            "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'spext_entry_translations'",
            [],
            |_| Ok(true),
        )
        .optional()?
        .unwrap_or(false);
    let mut stmt = conn.prepare(if has_translations {
        "SELECT id, CASE WHEN EXISTS (SELECT 1 FROM spext_entry_translations t
                 WHERE t.file_name = h.file_name AND t.status = 'translated')
             THEN transcription_text
             ELSE COALESCE(NULLIF(post_processed_text, ''), transcription_text) END
         FROM transcription_history h WHERE id > ?1 ORDER BY id"
    } else {
        "SELECT id, COALESCE(NULLIF(post_processed_text, ''), transcription_text)
         FROM transcription_history WHERE id > ?1 ORDER BY id"
    })?;
    let rows = stmt.query_map(params![after], |r| Ok((r.get(0)?, r.get(1)?)))?;
    rows.collect()
}

// ---------------------------------------------------------------------------
// 设置页
// ---------------------------------------------------------------------------

#[derive(Serialize, Debug, Clone, Type)]
pub struct LexiconTerm {
    pub id: String,
    pub term: String,
    pub pinyin: String,
    /// `manual` / `history` / `correction` / `import`
    pub source: String,
    pub uses: u32,
    pub last_used_at: Option<f64>,
    pub created_at: f64,
}

#[derive(Serialize, Debug, Clone, Type)]
pub struct LexiconPair {
    pub id: String,
    pub wrong: String,
    pub right: String,
    pub pinyin: String,
    /// `manual` / `import` / `learned`
    pub source: String,
    pub confirmed: bool,
    pub count: u32,
    /// 被否定的次数（系统换了以后用户又改回去、或用了「粘贴原文」）
    pub rejected: u32,
    /// 用户停用了
    pub disabled: bool,
    /// 改对时的句子，新的在前
    pub examples: Vec<String>,
    /// 被否定时的句子，新的在前
    pub counter_examples: Vec<String>,
    /// 满足直接替换的条件
    pub auto_replace: bool,
    /// `replace` 直接替换 / `hint` 只提示 / `contested` 有争议（像以前改对的句子时才提示）/ `blocked` 不再提示
    pub status: String,
}

#[derive(Serialize, Debug, Clone, Type)]
pub struct LexiconView {
    pub terms: Vec<LexiconTerm>,
    pub pairs: Vec<LexiconPair>,
    /// Handy「自定义词」里的词数（它们也参与匹配，在高级设置里管理）
    pub custom_words: u32,
    pub settings: LexiconSettings,
}

#[derive(Serialize, Debug, Clone, Type)]
pub struct LexiconImportResult {
    pub terms: u32,
    pub corrections: u32,
    pub skipped: u32,
}

#[derive(Serialize, Debug, Clone, Type)]
pub struct LexiconRebuildResult {
    pub scanned: u32,
    pub added: u32,
}

fn err(e: lexicon::store::Error) -> String {
    match e {
        lexicon::store::Error::Invalid(code) => code.to_string(),
        other => {
            warn!("Lexicon: {other}");
            "db".to_string()
        }
    }
}

pub(super) fn with_store<T>(
    f: impl FnOnce(&Store) -> lexicon::store::Result<T>,
) -> Result<T, String> {
    let state = state().ok_or("unavailable")?;
    let out = {
        let store = state.store.lock().map_err(|_| "db".to_string())?;
        f(&store).map_err(err)?
    };
    Ok(out)
}

/// 改了词库：重建索引。
pub(super) fn changed() {
    if let Some(s) = state() {
        rebuild(s);
    }
}

fn pair_status_code(p: &lexicon::store::PairRow) -> String {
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
    .to_string()
}

#[tauri::command]
#[specta::specta]
pub fn get_lexicon(app: AppHandle) -> Result<LexiconView, String> {
    let settings = crate::settings::get_settings(&app);
    let idx = index_for(&settings).ok_or("unavailable")?;
    let (terms, pairs) = with_store(|s| Ok((s.list_terms()?, s.list_pairs()?)))?;
    Ok(LexiconView {
        terms: terms
            .into_iter()
            .map(|t| LexiconTerm {
                id: t.id,
                term: t.term,
                pinyin: t.pinyin,
                source: t.source.code().into(),
                uses: t.uses.min(u32::MAX as u64) as u32,
                last_used_at: t.last_used_at.map(|v| v as f64),
                created_at: t.created_at as f64,
            })
            .collect(),
        pairs: pairs
            .into_iter()
            .map(|p| LexiconPair {
                auto_replace: idx.is_promoted(&p.id),
                status: pair_status_code(&p),
                rejected: p.rejected.min(u32::MAX as u64) as u32,
                disabled: p.disabled,
                counter_examples: p.counter_examples.clone(),
                id: p.id,
                wrong: p.wrong,
                right: p.right,
                pinyin: p.pinyin,
                source: p.source.code().into(),
                confirmed: p.confirmed,
                count: p.count.min(u32::MAX as u64) as u32,
                examples: p.examples,
            })
            .collect(),
        custom_words: settings.custom_words.len() as u32,
        settings: current_settings(),
    })
}

#[tauri::command]
#[specta::specta]
pub fn add_lexicon_term(term: String) -> Result<(), String> {
    with_store(|s| s.add_term(&term, Source::Manual).map(|_| ()))?;
    changed();
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn update_lexicon_term(id: String, term: String) -> Result<(), String> {
    with_store(|s| s.update_term(&id, &term))?;
    changed();
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn delete_lexicon_term(id: String) -> Result<(), String> {
    with_store(|s| s.delete_term(&id))?;
    changed();
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn add_lexicon_pair(wrong: String, right: String, confirmed: bool) -> Result<(), String> {
    with_store(|s| {
        s.add_pair(&wrong, &right, PairSource::Manual, confirmed, 1, None)
            .map(|_| ())
    })?;
    changed();
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn update_lexicon_pair(
    id: String,
    wrong: String,
    right: String,
    confirmed: bool,
) -> Result<(), String> {
    with_store(|s| s.update_pair(&id, &wrong, &right, confirmed))?;
    changed();
    Ok(())
}

/// 停用 / 启用一个改正对（学错了又不想删：删了以后再学到也不会加回来）。
#[tauri::command]
#[specta::specta]
pub fn set_lexicon_pair_disabled(id: String, disabled: bool) -> Result<(), String> {
    with_store(|s| s.set_pair_disabled(&id, disabled))?;
    changed();
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn delete_lexicon_pair(id: String) -> Result<(), String> {
    with_store(|s| s.delete_pair(&id))?;
    changed();
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn set_lexicon_settings(
    app: AppHandle,
    settings: LexiconSettings,
) -> Result<LexiconSettings, String> {
    let store = super::settings_store(&app)?;
    store.set(
        STORE_KEY,
        serde_json::to_value(&settings).map_err(|e| e.to_string())?,
    );
    let turned_on = settings.learn_from_history && !current_settings().learn_from_history;
    if let Some(s) = state() {
        if let Ok(mut g) = s.settings.write() {
            *g = settings.clone();
        }
    }
    if turned_on {
        // 关着期间的历史不补统计：从现在开始
        if let Some(last) = max_history_id() {
            with_store(|s| s.set_meta(WATERMARK_KEY, &last.to_string()))?;
        }
    }
    Ok(settings)
}

fn max_history_id() -> Option<i64> {
    let db = &state()?.history_db;
    let conn = Connection::open_with_flags(db, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).ok()?;
    conn.query_row(
        "SELECT COALESCE(MAX(id), 0) FROM transcription_history",
        [],
        |r| r.get(0),
    )
    .ok()
}

/// 「立即整理」：统计还没统计的历史，把够格的词加进词库。
#[tauri::command]
#[specta::specta]
pub async fn rebuild_lexicon_from_history() -> Result<LexiconRebuildResult, String> {
    let (scanned, added) = tauri::async_runtime::spawn_blocking(|| {
        let (scanned, mut added) = ingest_new_history()?;
        // 没有新历史也整理一次（门槛改过、删过词之后）
        if scanned == 0 {
            added = with_store(harvest::promote)?;
            changed();
        }
        Ok::<_, String>((scanned, added))
    })
    .await
    .map_err(|e| e.to_string())??;
    Ok(LexiconRebuildResult {
        scanned: scanned as u32,
        added: added as u32,
    })
}

/// 清掉所有从历史统计来的词和统计结果。
#[tauri::command]
#[specta::specta]
pub fn clear_history_lexicon() -> Result<u32, String> {
    let n = with_store(|s| s.clear_history_terms())?;
    changed();
    Ok(n as u32)
}

/// 导出到用户选的文件。`format` 是 `json` 或 `text`。
#[tauri::command]
#[specta::specta]
pub fn export_lexicon(path: String, format: String) -> Result<(), String> {
    let content = with_store(|s| {
        if format == "text" {
            io::export_text(s)
        } else {
            io::export_json(s)
        }
    })?;
    std::fs::write(&path, content).map_err(|e| {
        warn!("Lexicon export: {e}");
        "io".to_string()
    })
}

/// 从用户选的文件导入（JSON 或一行一个的文本，自动判断）。
#[tauri::command]
#[specta::specta]
pub fn import_lexicon(path: String) -> Result<LexiconImportResult, String> {
    let content = std::fs::read_to_string(&path).map_err(|_| "io".to_string())?;
    let r = with_store(|s| io::import(s, &content))?;
    changed();
    Ok(LexiconImportResult {
        terms: r.terms as u32,
        corrections: r.corrections as u32,
        skipped: r.skipped as u32,
    })
}

// ---------------------------------------------------------------------------
// 评测用（eval/correction/run.py --backend app 经 `spext::correction` 的测试调用）
// ---------------------------------------------------------------------------

/// 评测时每条用例用自己的一份词库：`{"lexicon": 导出格式, "history": [句子…]}`。
#[cfg(test)]
pub(crate) fn eval_index(fixture: &serde_json::Value) -> LexiconIndex {
    let lex = fixture.get("lexicon").map(|v| v.to_string());
    let history: Vec<String> = fixture
        .get("history")
        .and_then(|h| h.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|t| t.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    lexicon::index_from_fixture(lex.as_deref(), &history)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_lexicon_hotwords_for_the_small_qwen3_asr() {
        assert!(small_model("Qwen3-ASR-0.6B"));
        assert!(!small_model("Qwen3-ASR-1.7B"));
        assert!(!small_model("parakeet-tdt-0.6b-v3"));
    }

    #[test]
    fn settings_default_on() {
        let s = LexiconSettings::default();
        assert!(s.learn_from_history && s.hotwords && s.auto_replace);
        let parsed: LexiconSettings = serde_json::from_str(r#"{"hotwords":false}"#).unwrap();
        assert!(!parsed.hotwords && parsed.learn_from_history);
    }

    #[test]
    fn without_the_lexicon_nothing_changes() {
        // 没有初始化（测试、数据库打不开）：原样
        let s = crate::settings::get_default_settings();
        assert_eq!(replace("带电闹", &s), "带电闹");
        assert!(hints("这个会画", &s).hints.is_empty());
        assert_eq!(vocabulary(true, vec!["Handy".into()], &s), vec!["Handy"]);
    }

    #[test]
    fn eval_fixture_builds_a_lexicon() {
        let fx = serde_json::json!({
            "lexicon": {"terms": [{"term": "会话", "uses": 37}], "corrections": [{"wrong": "电闹", "right": "电脑", "count": 3}]},
            "history": ["把 pgvector 升级一下", "pgvector 的索引", "pgvector 很快"]
        });
        let idx = eval_index(&fx);
        assert_eq!(idx.candidates("这个会画太长了", 5)[0].suggestion, "会话");
        assert_eq!(idx.apply_replacements("带电闹").0, "带电脑");
        assert!(idx
            .hotwords(5, lexicon::now_ms(), &[])
            .contains(&"pgvector".to_string()));
    }
}
