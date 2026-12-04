//! 输入模式：每个模式一组快捷键，按哪个快捷键就用哪个模式输入（设计见 docs/m1.md 工作包 3）。
//!
//! 在 Handy 的机制上扩展，不另起一套：
//! - 模式的 id 就是它在 Handy `bindings` 里的 binding id。快捷键（各端不同、不同步）
//!   仍存在 `bindings[mode.id]`；模式的其他字段（以后要同步）存在设置文件的独立键
//!   `spext_modes` 下，不改 Handy 的 `AppSettings`。
//! - 两个默认模式沿用 Handy 原来的 binding id：`transcribe`（听写）和
//!   `transcribe_with_post_process`（听写并校正）；新建的模式是 `mode_<UUIDv7>`，
//!   用 `transcribe` 的动作，松开时按 binding id 取模式决定是否后处理、用哪套提示词。
//! - 服务商、密钥、模型和提示词列表仍是 Handy 全局那份；`post_process_enabled` 是 LLM
//!   后处理的总开关，不再决定哪个快捷键注册（由模式的启用状态决定）。
//!
//! 本文件的前半部分是纯逻辑（有单元测试），后半部分读写设置文件、注册快捷键、给前端的命令。

use crate::settings::{self, AppSettings, ShortcutActivation, ShortcutBinding};
use log::{debug, warn};
use serde::{Deserialize, Serialize};
use specta::Type;
use std::collections::HashMap;
use std::sync::Mutex;
use tauri::{AppHandle, Emitter};

/// 设置文件里存模式的键。
pub const STORE_KEY: &str = "spext_modes";
const STORE_VERSION: u32 = 1;

/// 默认模式「听写」，沿用 Handy 的 binding id。
pub const DICTATE_ID: &str = "transcribe";
/// 默认模式「听写并校正」，沿用 Handy 的 binding id。
pub const CORRECT_ID: &str = "transcribe_with_post_process";
/// 新建模式的 id 前缀。
const CUSTOM_PREFIX: &str = "mode_";
/// 新建模式用的 Handy 动作。
const CUSTOM_ACTION: &str = "transcribe";

pub const MAX_NAME_CHARS: usize = 40;

/// 冲突时 `change_binding` 返回的错误前缀，前端据此显示「已被「xx」使用」。
pub const CONFLICT_PREFIX: &str = "spext-shortcut-conflict:";

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Type)]
pub struct Mode {
    /// 同时是它在 `bindings` 里的 binding id。
    pub id: String,
    pub name: String,
    /// 停用的模式不注册快捷键。
    #[serde(default = "enabled_by_default")]
    pub enabled: bool,
    /// 触发方式；`None` 跟随通用设置里的 `shortcut_activation`。
    #[serde(default)]
    pub activation: Option<ShortcutActivation>,
    /// 识别方式：`None` 跟随全局默认，`"local"` 本地模型（全局选中的那个），
    /// `"online:<服务商 id>"` 线上识别（见 `spext::asr`）。
    #[serde(default)]
    pub model: Option<String>,
    /// 是否经 LLM 后处理。
    #[serde(default)]
    pub post_process: bool,
    /// 用哪套提示词（Handy `post_process_prompts` 里的 id）；`None` 用后处理页选中的那套。
    #[serde(default)]
    pub prompt_id: Option<String>,
    /// 翻译模式的目标语言（M4）：内置语言的代码（`en`、`zh-Hans`、`ja`…）或用户自己填的语言名。
    /// 设了就是翻译模式：一次 LLM 调用里校正 + 翻译（`spext::translate`），不用 `prompt_id`。
    #[serde(default)]
    pub target_language: Option<String>,
    /// 最后修改时间（毫秒），M5 同步时按它后写覆盖。
    #[serde(default)]
    pub updated_at: i64,
}

fn enabled_by_default() -> bool {
    true
}

#[derive(Serialize, Deserialize, Debug)]
struct ModesStore {
    version: u32,
    modes: Vec<Mode>,
}

// ---------------------------------------------------------------------------
// 纯逻辑
// ---------------------------------------------------------------------------

/// 新建模式的 binding id 是否属于模式（不含两个沿用 Handy id 的默认模式）。
pub fn is_custom_mode_id(id: &str) -> bool {
    id.starts_with(CUSTOM_PREFIX)
}

/// 这个 binding id 是否是给模式用的（默认模式的两个 id 也算）。
fn is_mode_slot(id: &str) -> bool {
    id == DICTATE_ID || id == CORRECT_ID || is_custom_mode_id(id)
}

/// 在 Handy 的 `ACTION_MAP` 里用哪个动作：新建的模式都用 `transcribe`。
pub fn action_id(binding_id: &str) -> &str {
    if is_custom_mode_id(binding_id) {
        CUSTOM_ACTION
    } else {
        binding_id
    }
}

/// 界面语言是中文时默认模式用中文名。
fn default_names(app_language: &str) -> (&'static str, &'static str) {
    if app_language.to_lowercase().starts_with("zh") {
        ("听写", "听写并校正")
    } else {
        ("Dictate", "Dictate & Correct")
    }
}

/// 从 Handy 的设置生成模式：旧设置迁移和全新安装都走这里（全新安装先写好 SPEXT 的默认设置）。
///
/// - `transcribe` → 「听写」：启用，原样输出。
/// - `transcribe_with_post_process` → 「听写并校正」：LLM 后处理；启用与否等于原来的
///   `post_process_enabled`（原来没开后处理的，这个快捷键本来就没注册）；
///   提示词跟随后处理页选中的那套，和原来一样。
/// - 触发方式都跟随通用设置，原来的 `shortcut_activation` 照旧生效。
pub fn modes_from_settings(settings: &AppSettings, now: i64) -> Vec<Mode> {
    let (dictate, correct) = default_names(&settings.app_language);
    let mut modes = vec![
        Mode {
            id: DICTATE_ID.to_string(),
            name: dictate.to_string(),
            enabled: true,
            activation: None,
            model: None,
            post_process: false,
            prompt_id: None,
            target_language: None,
            updated_at: now,
        },
        Mode {
            id: CORRECT_ID.to_string(),
            name: correct.to_string(),
            enabled: settings.post_process_enabled,
            activation: None,
            model: None,
            post_process: true,
            prompt_id: None,
            target_language: None,
            updated_at: now,
        },
    ];
    // 全新安装另有「说中文出英文」（`defaults` 给它加了快捷键；升级的用户没有这个 binding，不加）
    if settings
        .bindings
        .contains_key(super::translate::DEFAULT_MODE_ID)
    {
        modes.push(super::translate::default_mode(&settings.app_language, now));
    }
    modes
}

/// 从存储的值里读出模式。整体读不出时逐个读，坏掉的模式丢掉、其余保留；
/// 一个也没有（不该发生，最后一个模式删不掉）时返回 `None`，由调用方重新迁移。
fn parse_store(value: &serde_json::Value) -> Option<Vec<Mode>> {
    if let Ok(store) = serde_json::from_value::<ModesStore>(value.clone()) {
        return (!store.modes.is_empty()).then_some(store.modes);
    }
    let items = value.get("modes")?.as_array()?;
    let mut modes = Vec::new();
    for item in items {
        match serde_json::from_value::<Mode>(item.clone()) {
            Ok(mode) if !modes.iter().any(|m: &Mode| m.id == mode.id) => modes.push(mode),
            Ok(_) => {}
            Err(e) => warn!("Dropping an unreadable mode: {e}"),
        }
    }
    (!modes.is_empty()).then_some(modes)
}

/// 这个 binding 该不该注册成全局快捷键（取消键由 Handy 自己在录音时注册，调用方先跳过它）。
///
/// 模式的 binding：模式启用且设了快捷键才注册。默认模式被删掉后留下的 binding 不注册。
/// 其他 binding 照 Handy 原来的规则注册。
pub fn binding_active_in(modes: &[Mode], settings: &AppSettings, id: &str) -> bool {
    match modes.iter().find(|m| m.id == id) {
        Some(mode) => {
            mode.enabled
                && settings
                    .bindings
                    .get(id)
                    .is_some_and(|b| !b.current_binding.trim().is_empty())
        }
        None => !is_mode_slot(id),
    }
}

/// 这个 binding 按下时用哪种触发方式。
pub fn activation_in(
    modes: &[Mode],
    binding_id: &str,
    global: ShortcutActivation,
) -> ShortcutActivation {
    modes
        .iter()
        .find(|m| m.id == binding_id)
        .and_then(|m| m.activation)
        .unwrap_or(global)
}

/// 历史里记下的模式。
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Type)]
pub struct ModeRef {
    pub id: String,
    pub name: String,
}

/// 一次输入用哪个模式、怎么处理。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionMode {
    pub post_process: bool,
    /// 覆盖后处理页选中的提示词；`None` 不覆盖。
    pub prompt_id: Option<String>,
    pub mode: Option<ModeRef>,
}

/// 按 binding id 决定这次输入是否后处理、用哪套提示词。
///
/// 模式要后处理，还要 LLM 后处理总开关（`post_process_enabled`）开着。
/// 模式引用的提示词已被删除时跟随后处理页选中的那套。
/// 不属于任何模式的 binding（命令行、信号触发的 Handy 动作）照 Handy 原来的行为。
pub fn session_in(
    modes: &[Mode],
    settings: &AppSettings,
    binding_id: &str,
    action_post_process: bool,
) -> SessionMode {
    let Some(mode) = modes.iter().find(|m| m.id == binding_id) else {
        return SessionMode {
            post_process: action_post_process,
            prompt_id: None,
            mode: None,
        };
    };
    // 翻译模式用虚拟的提示词 id（`spext_translate:<目标语言>`），由 `spext::translate` 处理
    let prompt_id = match mode.target_language.as_deref() {
        Some(target) => Some(super::translate::prompt_id_for(target)),
        None => mode
            .prompt_id
            .clone()
            .filter(|id| settings.post_process_prompts.iter().any(|p| &p.id == id)),
    };
    SessionMode {
        post_process: (mode.post_process || mode.target_language.is_some())
            && settings.post_process_enabled,
        prompt_id,
        mode: Some(ModeRef {
            id: mode.id.clone(),
            name: mode.name.clone(),
        }),
    }
}

/// 用模式的提示词覆盖后处理页选中的那套（只影响这一次后处理用的设置副本）。
pub fn with_prompt(mut settings: AppSettings, prompt_id: Option<&str>) -> AppSettings {
    if let Some(id) = prompt_id {
        if super::translate::is_translate_prompt(id)
            || settings.post_process_prompts.iter().any(|p| p.id == id)
        {
            settings.post_process_selected_prompt_id = Some(id.to_string());
        }
    }
    settings
}

/// 给 `binding_id` 设成 `binding` 会和谁冲突：其他模式（含停用的）和 Handy 的其他快捷键
/// （取消键等）。默认模式被删掉后留下的 binding 不算。返回给前端的错误串。
pub fn find_conflict(
    modes: &[Mode],
    settings: &AppSettings,
    binding_id: &str,
    binding: &str,
) -> Option<String> {
    let mut others: Vec<&ShortcutBinding> = settings
        .bindings
        .values()
        .filter(|b| b.id != binding_id)
        .filter(|b| !is_mode_slot(&b.id) || modes.iter().any(|m| m.id == b.id))
        .collect();
    others.sort_by(|a, b| a.id.cmp(&b.id));
    let hit = others
        .into_iter()
        .find(|b| super::hotkeys::same_combo(&b.current_binding, binding))?;
    Some(match modes.iter().find(|m| m.id == hit.id) {
        Some(mode) => format!("{CONFLICT_PREFIX}mode:{}", mode.name),
        None => format!("{CONFLICT_PREFIX}binding:{}", hit.id),
    })
}

fn validate_name(name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("The mode name cannot be empty".to_string());
    }
    if name.chars().count() > MAX_NAME_CHARS {
        return Err(format!(
            "The mode name can have at most {MAX_NAME_CHARS} characters"
        ));
    }
    Ok(name.to_string())
}

fn new_mode_id() -> String {
    format!("{CUSTOM_PREFIX}{}", uuid::Uuid::now_v7().simple())
}

/// 新建一个模式（原样输出、没有快捷键），加在最后。
fn create_in(modes: &mut Vec<Mode>, name: &str, now: i64) -> Result<Mode, String> {
    let mode = Mode {
        id: new_mode_id(),
        name: validate_name(name)?,
        enabled: true,
        activation: None,
        model: None,
        post_process: false,
        prompt_id: None,
        target_language: None,
        updated_at: now,
    };
    modes.push(mode.clone());
    Ok(mode)
}

/// 用前端传来的模式更新同 id 的模式；返回更新后的模式和启用状态是否变了。
fn update_in(modes: &mut [Mode], update: Mode, now: i64) -> Result<(Mode, bool), String> {
    let name = validate_name(&update.name)?;
    if let Some(route) = update.model.as_deref() {
        if spext_core::asr::parse_route(Some(route)).is_none() {
            return Err(format!("Invalid recognition route '{route}'"));
        }
    }
    let target_language = super::translate::normalize_target(update.target_language.as_deref())?;
    let mode = modes
        .iter_mut()
        .find(|m| m.id == update.id)
        .ok_or_else(|| format!("Mode '{}' not found", update.id))?;
    let enabled_changed = mode.enabled != update.enabled;
    *mode = Mode {
        name,
        updated_at: now,
        // 翻译模式一定经过 LLM
        post_process: update.post_process || target_language.is_some(),
        target_language,
        ..update
    };
    Ok((mode.clone(), enabled_changed))
}

/// 删除一个模式；最后一个模式不能删。
fn delete_in(modes: &mut Vec<Mode>, id: &str) -> Result<Mode, String> {
    let index = modes
        .iter()
        .position(|m| m.id == id)
        .ok_or_else(|| format!("Mode '{id}' not found"))?;
    if modes.len() <= 1 {
        return Err("Cannot delete the last mode".to_string());
    }
    Ok(modes.remove(index))
}

/// 按给定的 id 顺序重排；必须正好是现有模式的一个排列。
fn reorder_in(modes: &mut Vec<Mode>, ids: &[String]) -> Result<(), String> {
    let mut by_id: HashMap<&str, Mode> = modes.iter().map(|m| (m.id.as_str(), m.clone())).collect();
    if ids.len() != modes.len() {
        return Err("The new order must list every mode once".to_string());
    }
    let mut reordered = Vec::with_capacity(ids.len());
    for id in ids {
        reordered.push(
            by_id
                .remove(id.as_str())
                .ok_or_else(|| "The new order must list every mode once".to_string())?,
        );
    }
    *modes = reordered;
    Ok(())
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

// ---------------------------------------------------------------------------
// 读写设置文件
// ---------------------------------------------------------------------------

/// 串行化模式的读改写（迁移、增删改、排序）。
static LOCK: Mutex<()> = Mutex::new(());

fn lock() -> std::sync::MutexGuard<'static, ()> {
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

fn save(app: &AppHandle, modes: &[Mode]) {
    let Ok(store) = super::settings_store(app) else {
        return;
    };
    let value = serde_json::to_value(ModesStore {
        version: STORE_VERSION,
        modes: modes.to_vec(),
    });
    match value {
        Ok(value) => {
            store.set(STORE_KEY, value);
            if let Err(e) = store.save() {
                warn!("Failed to save modes: {e}");
            }
            // M5：模式不在数据库里，告诉同步线程有改动
            super::sync::nudge();
        }
        Err(e) => warn!("Failed to serialize modes: {e}"),
    }
}

/// 调用方已持有 [`LOCK`]。设置文件里还没有模式时从 Handy 的设置迁移并写回。
fn load_locked(app: &AppHandle) -> Vec<Mode> {
    let stored = super::settings_store(app)
        .ok()
        .and_then(|store| store.get(STORE_KEY));
    if let Some(modes) = stored.as_ref().and_then(parse_store) {
        return modes;
    }
    let settings = settings::get_settings(app);
    let modes = modes_from_settings(&settings, now_ms());
    debug!(
        "Creating modes from Handy's settings: {:?}",
        modes.iter().map(|m| (&m.id, m.enabled)).collect::<Vec<_>>()
    );
    save(app, &modes);
    modes
}

/// 当前的模式（按界面里的顺序）。第一次读时从 Handy 的设置迁移。
pub fn load(app: &AppHandle) -> Vec<Mode> {
    let _guard = lock();
    load_locked(app)
}

/// 同步（M5）：别的设备改了模式，整份换成合并后的（`spext::sync::docs` 已经保留了本机的启用、触发方式、识别方式）。
pub(crate) fn replace_from_sync(app: &AppHandle, modes: Vec<Mode>) {
    if modes.is_empty() {
        return;
    }
    let _guard = lock();
    save(app, &modes);
}

/// 同步（M5）合并完模式之后：别的设备新建的自定义模式在本机加一个空快捷键的 binding（和新建模式一样），
/// 删掉的模式注销快捷键、去掉 binding。
pub(crate) fn after_sync(app: &AppHandle) {
    let modes = load(app);
    let mut settings = settings::get_settings(app);
    let mut changed = false;
    for m in modes.iter().filter(|m| is_custom_mode_id(&m.id)) {
        match settings.bindings.get_mut(&m.id) {
            Some(b) if b.name != m.name => {
                b.name = m.name.clone();
                changed = true;
            }
            Some(_) => {}
            None => {
                settings.bindings.insert(
                    m.id.clone(),
                    ShortcutBinding {
                        id: m.id.clone(),
                        name: m.name.clone(),
                        description: String::new(),
                        default_binding: String::new(),
                        current_binding: String::new(),
                    },
                );
                changed = true;
            }
        }
    }
    let gone: Vec<String> = settings
        .bindings
        .keys()
        .filter(|id| is_custom_mode_id(id) && !modes.iter().any(|m| &m.id == *id))
        .cloned()
        .collect();
    for id in gone {
        if let Some(binding) = settings.bindings.remove(&id) {
            if !binding.current_binding.trim().is_empty() {
                let _ = crate::shortcut::unregister_shortcut(app, binding);
            }
            changed = true;
        }
    }
    if changed {
        settings::write_settings(app, settings);
    }
    crate::secure_input::reconcile_fallback(app);
}

/// 给 Handy 注册快捷键的地方用：这个 binding 该不该注册。
pub fn binding_active(app: &AppHandle, settings: &AppSettings, id: &str) -> bool {
    binding_active_in(&load(app), settings, id)
}

/// 给 Handy 按键事件用：这个 binding 的触发方式。
pub fn activation_for(
    app: &AppHandle,
    binding_id: &str,
    global: ShortcutActivation,
) -> ShortcutActivation {
    if !is_mode_slot(binding_id) {
        return global;
    }
    activation_in(&load(app), binding_id, global)
}

/// 给 Handy 转写动作用：这次输入是否后处理、用哪套提示词、记哪个模式。
pub fn session_for(app: &AppHandle, binding_id: &str, action_post_process: bool) -> SessionMode {
    session_in(
        &load(app),
        &settings::get_settings(app),
        binding_id,
        action_post_process,
    )
}

/// 开始录音时告诉悬浮窗是哪个模式（不属于模式的 binding 发 `null`，悬浮窗不显示模式名）。
pub fn announce(app: &AppHandle, binding_id: &str) {
    let name = load(app)
        .into_iter()
        .find(|m| m.id == binding_id)
        .map(|m| m.name);
    if let Err(e) = app.emit_to("recording_overlay", "spext-overlay-mode", name) {
        debug!("Failed to send the mode to the overlay: {e}");
    }
}

/// Handy 启动注册、切换键盘实现时用的「默认快捷键」表，加上模式的 binding。
///
/// 模式的「默认值」取存在设置里的 `default_binding`（Windows 新安装的默认快捷键和上游
/// 不同，新建模式没有默认值），快捷键在新的键盘实现下不可用时重置成它。
pub fn with_mode_bindings(
    app: &AppHandle,
    mut defaults: HashMap<String, ShortcutBinding>,
) -> HashMap<String, ShortcutBinding> {
    let settings = settings::get_settings(app);
    for mode in load(app) {
        if let Some(stored) = settings.bindings.get(&mode.id) {
            let mut binding = stored.clone();
            binding.current_binding = stored.default_binding.clone();
            defaults.insert(mode.id.clone(), binding);
        }
    }
    defaults
}

/// 改快捷键前检查冲突（Handy 的 `change_binding` 开头调用）。
pub fn check_conflict(
    app: &AppHandle,
    settings: &AppSettings,
    binding_id: &str,
    binding: &str,
) -> Result<(), String> {
    match find_conflict(&load(app), settings, binding_id, binding) {
        Some(error) => {
            debug!("Shortcut '{binding}' for '{binding_id}' conflicts: {error}");
            Err(error)
        }
        None => Ok(()),
    }
}

/// 按模式现在的状态注册或注销它的快捷键。
fn apply_registration(app: &AppHandle, id: &str) {
    let settings = settings::get_settings(app);
    let Some(binding) = settings.bindings.get(id).cloned() else {
        return;
    };
    if binding.current_binding.trim().is_empty() {
        return;
    }
    let result = if binding_active(app, &settings, id) {
        crate::shortcut::register_shortcut(app, binding)
    } else {
        crate::shortcut::unregister_shortcut(app, binding)
    };
    if let Err(e) = result {
        debug!("Updating the registration of '{id}': {e}");
    }
    crate::secure_input::reconcile_fallback(app);
}

/// Handy 的 `change_binding` 改完后调用：停用模式的新快捷键不留在注册里。
pub fn drop_if_inactive(app: &AppHandle, id: &str) {
    let settings = settings::get_settings(app);
    if is_mode_slot(id) && !binding_active(app, &settings, id) {
        if let Some(binding) = settings.bindings.get(id).cloned() {
            let _ = crate::shortcut::unregister_shortcut(app, binding);
        }
    }
}

// ---------------------------------------------------------------------------
// 给前端的命令
// ---------------------------------------------------------------------------

#[tauri::command]
#[specta::specta]
pub fn get_modes(app: AppHandle) -> Vec<Mode> {
    load(&app)
}

/// 新建模式：原样输出、没有快捷键，加在最后。
#[tauri::command]
#[specta::specta]
pub fn create_mode(app: AppHandle, name: String) -> Result<Mode, String> {
    let _guard = lock();
    let mut modes = load_locked(&app);
    let mode = create_in(&mut modes, &name, now_ms())?;
    let mut settings = settings::get_settings(&app);
    settings.bindings.insert(
        mode.id.clone(),
        ShortcutBinding {
            id: mode.id.clone(),
            name: mode.name.clone(),
            description: String::new(),
            default_binding: String::new(),
            current_binding: String::new(),
        },
    );
    settings::write_settings(&app, settings);
    save(&app, &modes);
    Ok(mode)
}

/// 修改模式（名称、启用、触发方式、后处理、提示词）。
///
/// 启用了要 LLM 后处理的模式时顺手打开后处理总开关，否则这个模式只会原样输出。
#[tauri::command]
#[specta::specta]
pub fn update_mode(app: AppHandle, mode: Mode) -> Result<Mode, String> {
    let (updated, enabled_changed) = {
        let _guard = lock();
        let mut modes = load_locked(&app);
        let result = update_in(&mut modes, mode, now_ms())?;
        save(&app, &modes);
        result
    };

    let mut settings = settings::get_settings(&app);
    let mut changed = false;
    if updated.enabled && updated.post_process && !settings.post_process_enabled {
        settings.post_process_enabled = true;
        changed = true;
    }
    if is_custom_mode_id(&updated.id) {
        if let Some(binding) = settings.bindings.get_mut(&updated.id) {
            if binding.name != updated.name {
                binding.name = updated.name.clone();
                changed = true;
            }
        }
    }
    if changed {
        settings::write_settings(&app, settings);
    }
    if enabled_changed {
        apply_registration(&app, &updated.id);
    }
    Ok(updated)
}

/// 删除模式并注销它的快捷键；最后一个模式不能删。
#[tauri::command]
#[specta::specta]
pub fn delete_mode(app: AppHandle, id: String) -> Result<(), String> {
    {
        let _guard = lock();
        let mut modes = load_locked(&app);
        delete_in(&mut modes, &id)?;
        save(&app, &modes);
    }
    let mut settings = settings::get_settings(&app);
    if let Some(binding) = settings.bindings.get(&id).cloned() {
        if !binding.current_binding.trim().is_empty() {
            let _ = crate::shortcut::unregister_shortcut(&app, binding);
        }
        // 默认模式的 binding 留着（Handy 读设置时会补回默认 binding），只是不再注册。
        if is_custom_mode_id(&id) {
            settings.bindings.remove(&id);
            settings::write_settings(&app, settings);
        }
    }
    crate::secure_input::reconcile_fallback(&app);
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn reorder_modes(app: AppHandle, ids: Vec<String>) -> Result<Vec<Mode>, String> {
    let _guard = lock();
    let mut modes = load_locked(&app);
    reorder_in(&mut modes, &ids)?;
    save(&app, &modes);
    Ok(modes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{get_default_settings, LLMPrompt};

    fn settings_with(language: &str, post_process_enabled: bool) -> AppSettings {
        let mut settings = get_default_settings();
        settings.app_language = language.to_string();
        settings.post_process_enabled = post_process_enabled;
        settings
    }

    fn set_binding(settings: &mut AppSettings, id: &str, binding: &str) {
        settings.bindings.insert(
            id.to_string(),
            ShortcutBinding {
                id: id.to_string(),
                name: id.to_string(),
                description: String::new(),
                default_binding: String::new(),
                current_binding: binding.to_string(),
            },
        );
    }

    // ---- 迁移 ----

    #[test]
    fn upgrading_without_post_processing_keeps_the_correct_mode_off() {
        let settings = settings_with("zh-Hans-CN", false);
        let modes = modes_from_settings(&settings, 1);
        assert_eq!(modes.len(), 2);
        assert_eq!(modes[0].id, DICTATE_ID);
        assert_eq!(modes[0].name, "听写");
        assert!(modes[0].enabled && !modes[0].post_process);
        assert_eq!(modes[1].id, CORRECT_ID);
        assert_eq!(modes[1].name, "听写并校正");
        assert!(modes[1].post_process);
        assert!(!modes[1].enabled, "原来没开后处理，快捷键本来就没注册");
        // 原来的快捷键不动：binding 就是 Handy 原来的那组
        assert!(binding_active_in(&modes, &settings, DICTATE_ID));
        assert!(!binding_active_in(&modes, &settings, CORRECT_ID));
    }

    #[test]
    fn upgrading_with_post_processing_keeps_both_shortcuts() {
        let mut settings = settings_with("en-US", true);
        settings.post_process_selected_prompt_id = Some("default_improve_transcriptions".into());
        let modes = modes_from_settings(&settings, 1);
        assert_eq!(modes[0].name, "Dictate");
        assert!(modes[1].enabled);
        assert!(binding_active_in(&modes, &settings, DICTATE_ID));
        assert!(binding_active_in(&modes, &settings, CORRECT_ID));
        // 提示词跟随后处理页选中的那套，和原来一样
        assert_eq!(modes[1].prompt_id, None);
        let session = session_in(&modes, &settings, CORRECT_ID, true);
        assert!(session.post_process);
        let used = with_prompt(settings.clone(), session.prompt_id.as_deref());
        assert_eq!(
            used.post_process_selected_prompt_id.as_deref(),
            Some("default_improve_transcriptions")
        );
    }

    /// 一份 Handy 0.10 写的设置文件：改过快捷键、开着后处理、用按住说话。
    #[test]
    fn an_old_handy_store_becomes_two_modes_without_losing_anything() {
        let stored = serde_json::json!({
            "bindings": {
                "transcribe": {
                    "id": "transcribe", "name": "Transcribe", "description": "",
                    "default_binding": "option+space", "current_binding": "f13"
                },
                "transcribe_with_post_process": {
                    "id": "transcribe_with_post_process", "name": "Transcribe with Post-Processing",
                    "description": "", "default_binding": "option+shift+space",
                    "current_binding": "f14"
                },
                "cancel": {
                    "id": "cancel", "name": "Cancel", "description": "",
                    "default_binding": "escape", "current_binding": "escape"
                }
            },
            "shortcut_activation": "push_to_talk",
            "app_language": "zh-Hans",
            "post_process_enabled": true,
            "post_process_selected_prompt_id": "default_improve_transcriptions"
        });
        let settings: AppSettings = serde_json::from_value(stored).unwrap();
        let modes = modes_from_settings(&settings, 1);
        assert!(modes.iter().all(|m| m.enabled));
        // 快捷键还是原来那组（binding 没动，模式只靠 id 指向它）
        assert_eq!(settings.bindings[&modes[0].id].current_binding, "f13");
        assert_eq!(settings.bindings[&modes[1].id].current_binding, "f14");
        // 触发方式、后处理、提示词照旧
        let global = settings.shortcut_activation;
        assert_eq!(global, ShortcutActivation::PushToTalk);
        assert_eq!(activation_in(&modes, DICTATE_ID, global), global);
        assert!(!session_in(&modes, &settings, DICTATE_ID, false).post_process);
        let correct = session_in(&modes, &settings, CORRECT_ID, true);
        assert!(correct.post_process);
        assert_eq!(
            with_prompt(settings.clone(), correct.prompt_id.as_deref())
                .post_process_selected_prompt_id
                .as_deref(),
            Some("default_improve_transcriptions")
        );
        // 两个快捷键都注册，取消键之外没有别的冲突
        assert!(binding_active_in(&modes, &settings, DICTATE_ID));
        assert!(binding_active_in(&modes, &settings, CORRECT_ID));
        assert_eq!(find_conflict(&modes, &settings, DICTATE_ID, "f13"), None);
        assert!(find_conflict(&modes, &settings, DICTATE_ID, "f14").is_some());
    }

    #[test]
    fn migrated_modes_follow_the_global_activation() {
        let settings = settings_with("zh", true);
        let modes = modes_from_settings(&settings, 1);
        for id in [DICTATE_ID, CORRECT_ID] {
            assert_eq!(
                activation_in(&modes, id, ShortcutActivation::PushToTalk),
                ShortcutActivation::PushToTalk
            );
        }
    }

    #[test]
    fn stored_modes_are_read_back_and_broken_ones_dropped() {
        let settings = settings_with("zh", true);
        let modes = modes_from_settings(&settings, 1);
        let value = serde_json::to_value(ModesStore {
            version: STORE_VERSION,
            modes: modes.clone(),
        })
        .unwrap();
        assert_eq!(parse_store(&value), Some(modes.clone()));

        let mut broken = value.clone();
        broken["modes"][1]["activation"] = serde_json::json!("no_such_activation");
        assert_eq!(parse_store(&broken), Some(vec![modes[0].clone()]));

        assert_eq!(parse_store(&serde_json::json!({"modes": []})), None);
        assert_eq!(parse_store(&serde_json::json!("garbage")), None);
    }

    #[test]
    fn missing_fields_get_defaults() {
        let mode: Mode = serde_json::from_value(serde_json::json!({
            "id": "mode_x",
            "name": "x"
        }))
        .unwrap();
        assert!(mode.enabled);
        assert!(!mode.post_process);
        assert_eq!(mode.activation, None);
        assert_eq!(mode.target_language, None);
    }

    // ---- 增删改、排序 ----

    #[test]
    fn create_update_delete_and_reorder() {
        let mut settings = settings_with("zh", true);
        let mut modes = modes_from_settings(&settings, 1);

        let created = create_in(&mut modes, "  翻成英文 ", 2).unwrap();
        assert!(is_custom_mode_id(&created.id));
        assert_eq!(created.name, "翻成英文");
        assert!(created.enabled && !created.post_process);
        assert_eq!(modes.len(), 3);
        assert_eq!(action_id(&created.id), "transcribe");
        assert_eq!(action_id(DICTATE_ID), DICTATE_ID);
        assert_eq!(action_id(CORRECT_ID), CORRECT_ID);

        // 没设快捷键之前不注册
        set_binding(&mut settings, &created.id, "");
        assert!(!binding_active_in(&modes, &settings, &created.id));
        set_binding(&mut settings, &created.id, "f4");
        assert!(binding_active_in(&modes, &settings, &created.id));

        assert!(create_in(&mut modes, "   ", 3).is_err());
        assert!(create_in(&mut modes, &"长".repeat(MAX_NAME_CHARS + 1), 3).is_err());

        let mut update = created.clone();
        update.name = "翻译".into();
        update.post_process = true;
        update.prompt_id = Some("default_improve_transcriptions".into());
        update.activation = Some(ShortcutActivation::Toggle);
        let (updated, enabled_changed) = update_in(&mut modes, update, 5).unwrap();
        assert!(!enabled_changed);
        assert_eq!(updated.updated_at, 5);
        assert_eq!(
            activation_in(&modes, &created.id, ShortcutActivation::HoldOrToggle),
            ShortcutActivation::Toggle
        );
        let session = session_in(&modes, &settings, &created.id, false);
        assert!(session.post_process);
        assert_eq!(
            session.prompt_id.as_deref(),
            Some("default_improve_transcriptions")
        );
        assert_eq!(session.mode.unwrap().name, "翻译");

        let mut disable = updated.clone();
        disable.enabled = false;
        let (_, enabled_changed) = update_in(&mut modes, disable, 6).unwrap();
        assert!(enabled_changed);
        assert!(!binding_active_in(&modes, &settings, &created.id));

        let mut unknown = updated.clone();
        unknown.id = "mode_missing".into();
        assert!(update_in(&mut modes, unknown, 7).is_err());

        let ids: Vec<String> = modes.iter().rev().map(|m| m.id.clone()).collect();
        reorder_in(&mut modes, &ids).unwrap();
        assert_eq!(modes[0].id, created.id);
        assert!(reorder_in(&mut modes, &ids[..2]).is_err());
        assert!(reorder_in(
            &mut modes,
            &[ids[0].clone(), ids[0].clone(), ids[1].clone()]
        )
        .is_err());

        delete_in(&mut modes, &created.id).unwrap();
        assert_eq!(modes.len(), 2);
        // 删掉的新模式不再注册
        assert!(!binding_active_in(&modes, &settings, &created.id));
        delete_in(&mut modes, DICTATE_ID).unwrap();
        // 默认模式删掉后，Handy 补回的那个 binding 也不注册
        assert!(!binding_active_in(&modes, &settings, DICTATE_ID));
        assert!(
            delete_in(&mut modes, CORRECT_ID).is_err(),
            "最后一个模式不能删"
        );
        // 不属于模式的 binding 照旧
        assert!(binding_active_in(&modes, &settings, "test"));
    }

    #[test]
    fn translation_modes_use_the_virtual_prompt_and_always_post_process() {
        let settings = settings_with("zh-Hans", true);
        let mut modes = modes_from_settings(&settings, 1);
        let created = create_in(&mut modes, "说中文出日文", 2).unwrap();
        let mut update = created.clone();
        update.target_language = Some("  ja ".into());
        update.prompt_id = Some("default_improve_transcriptions".into());
        let (updated, _) = update_in(&mut modes, update, 3).unwrap();
        assert_eq!(updated.target_language.as_deref(), Some("ja"));
        assert!(updated.post_process);
        let session = session_in(&modes, &settings, &created.id, false);
        assert!(session.post_process);
        assert_eq!(session.prompt_id.as_deref(), Some("spext_translate:ja"));
        let used = with_prompt(settings.clone(), session.prompt_id.as_deref());
        assert_eq!(
            used.post_process_selected_prompt_id.as_deref(),
            Some("spext_translate:ja")
        );
        // 自己填的语言照样可以；空的等于不翻译；太长的不收
        let mut custom = updated.clone();
        custom.target_language = Some("泰语".into());
        assert_eq!(
            update_in(&mut modes, custom, 4)
                .unwrap()
                .0
                .target_language
                .as_deref(),
            Some("泰语")
        );
        let mut cleared = updated.clone();
        cleared.target_language = Some("  ".into());
        assert_eq!(
            update_in(&mut modes, cleared, 5).unwrap().0.target_language,
            None
        );
        let mut long = updated.clone();
        long.target_language = Some("语".repeat(100));
        assert!(update_in(&mut modes, long, 6).is_err());
        // 总开关关着：原样输出
        let off = settings_with("zh-Hans", false);
        assert!(!session_in(&modes, &off, &created.id, false).post_process);
    }

    #[test]
    fn global_switch_off_means_raw_output() {
        let settings = settings_with("zh", false);
        let mut modes = modes_from_settings(&settings, 1);
        modes[1].enabled = true;
        let session = session_in(&modes, &settings, CORRECT_ID, true);
        assert!(!session.post_process);
        assert_eq!(session.mode.unwrap().id, CORRECT_ID);
    }

    #[test]
    fn deleted_prompt_falls_back_to_the_selected_one() {
        let mut settings = settings_with("zh", true);
        settings.post_process_prompts.push(LLMPrompt {
            id: "p2".into(),
            name: "p2".into(),
            prompt: "x ${output}".into(),
        });
        settings.post_process_selected_prompt_id = Some("default_improve_transcriptions".into());
        let mut modes = modes_from_settings(&settings, 1);
        modes[1].prompt_id = Some("p2".into());
        assert_eq!(
            session_in(&modes, &settings, CORRECT_ID, true)
                .prompt_id
                .as_deref(),
            Some("p2")
        );
        settings.post_process_prompts.retain(|p| p.id != "p2");
        let session = session_in(&modes, &settings, CORRECT_ID, true);
        assert_eq!(session.prompt_id, None);
        assert_eq!(
            with_prompt(settings.clone(), Some("p2")).post_process_selected_prompt_id,
            settings.post_process_selected_prompt_id
        );
    }

    #[test]
    fn bindings_outside_modes_keep_handy_behavior() {
        let settings = settings_with("zh", true);
        let modes = modes_from_settings(&settings, 1);
        let session = session_in(&modes, &settings, "something_else", true);
        assert_eq!(
            session,
            SessionMode {
                post_process: true,
                prompt_id: None,
                mode: None
            }
        );
        assert_eq!(
            activation_in(&modes, "something_else", ShortcutActivation::Toggle),
            ShortcutActivation::Toggle
        );
    }

    // ---- 冲突检测 ----

    #[test]
    fn conflicts_with_other_modes_and_handy_shortcuts() {
        let mut settings = settings_with("zh", true);
        set_binding(&mut settings, DICTATE_ID, "option+space");
        set_binding(&mut settings, CORRECT_ID, "option+shift+space");
        set_binding(&mut settings, "cancel", "escape");
        let mut modes = modes_from_settings(&settings, 1);
        let custom = create_in(&mut modes, "翻译", 2).unwrap();
        set_binding(&mut settings, &custom.id, "");

        assert_eq!(
            find_conflict(&modes, &settings, &custom.id, "alt+space"),
            Some(format!("{CONFLICT_PREFIX}mode:听写"))
        );
        assert_eq!(
            find_conflict(&modes, &settings, &custom.id, "shift+option+space"),
            Some(format!("{CONFLICT_PREFIX}mode:听写并校正"))
        );
        assert_eq!(
            find_conflict(&modes, &settings, &custom.id, "esc"),
            Some(format!("{CONFLICT_PREFIX}binding:cancel"))
        );
        assert_eq!(
            find_conflict(&modes, &settings, &custom.id, "option_left+space"),
            Some(format!("{CONFLICT_PREFIX}mode:听写"))
        );
        assert_eq!(find_conflict(&modes, &settings, &custom.id, "f4"), None);
        // 设回自己原来的快捷键不算冲突
        assert_eq!(
            find_conflict(&modes, &settings, DICTATE_ID, "option+space"),
            None
        );
        // 停用的模式也算（以后启用时会撞上）
        modes[1].enabled = false;
        assert!(find_conflict(&modes, &settings, &custom.id, "option+shift+space").is_some());
        // 被删掉的默认模式留下的 binding 不算
        delete_in(&mut modes, CORRECT_ID).unwrap();
        assert_eq!(
            find_conflict(&modes, &settings, &custom.id, "option+shift+space"),
            None
        );
    }
}
