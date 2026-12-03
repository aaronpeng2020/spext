//! 状态机：打字 → 停顿 → 读上下文 → 请求 → 显示 → 接受 / 按词接受 / 吃前缀 / 丢弃 / Esc。
//!
//! 不碰系统、不开线程：调用方（[`super::runner`]）把事件和当前时间（毫秒）交给 [`Controller::handle`]，
//! 拿回要做的动作（[`Action`]），做完把结果（读到的上下文、引擎的回答、写入的结果）作为新事件再交回来。
//! 所以整个流程能在单测里一步步走。

use super::geometry::{font_size, Caret};
use super::insert::{InsertMethod, Verify};
use super::keys::{Binding, Key, KeyEvent};
use super::policy::{self, AppPolicy, CompositionTracker, InputSource, Skip};
use super::{AppInfo, Field, Ghost, Offer, Proposal, Request};
use crate::autocomplete::HideReason;
use serde::Serialize;

/// 设置。
#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    /// 最后一个打字键之后停多久出联想
    pub pause_ms: u64,
    /// 照着灰字打了一个字之后，多久读一次上下文（吃前缀）
    pub follow_ms: u64,
    /// 打字时多久预热一次（节流）
    pub prewarm_every_ms: u64,
    /// 按键之后等多久再读上下文预热（让应用先处理完这个键）
    pub prewarm_delay_ms: u64,
    /// 灰字最多显示多久（到时收起；拦截也只在这之前吞键）
    pub visible_ms: u64,
    /// 模型在加载时，隔多久再试
    pub loading_retry_ms: u64,
    pub loading_retries: u32,
    pub accept: Binding,
    pub word: Binding,
    pub apps: AppPolicy,
    /// 强制用粘贴写入的应用
    pub paste_apps: Vec<String>,
    /// 中日韩输入法激活时改用粘贴（macOS 要：输入法可能吞掉合成的 Unicode 按键；Windows 上微软拼音实测不吞，
    /// 不用，见 docs/m3.md 工作包 3）
    pub paste_when_cjk: bool,
    /// 光标前最多读多少个字
    pub max_before: usize,
    /// Electron 应用打开辅助功能树（`AXManualAccessibility`）
    pub electron_ax: bool,
    /// Chrome 系浏览器打开完整辅助功能（`AXEnhancedUserInterface`）
    pub chrome_ax: bool,
}

pub const DEFAULT_PAUSE_MS: u64 = 200;
pub const MIN_PAUSE_MS: u64 = 50;
pub const MAX_PAUSE_MS: u64 = 1500;

impl Default for Config {
    fn default() -> Self {
        Self {
            pause_ms: DEFAULT_PAUSE_MS,
            follow_ms: 30,
            prewarm_every_ms: 300,
            prewarm_delay_ms: 40,
            visible_ms: 15_000,
            loading_retry_ms: 500,
            loading_retries: 4,
            accept: Binding::Tab,
            word: Binding::AltRight,
            apps: AppPolicy::default(),
            paste_apps: Vec::new(),
            paste_when_cjk: true,
            max_before: 1500,
            electron_ax: true,
            chrome_ax: false,
        }
    }
}

/// 读上下文是为了什么。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    /// 打字中，把前文算进缓存
    Prewarm,
    /// 停顿了，要联想
    Suggest,
    /// 照着灰字打了字（或按词接受了），看能不能接着显示剩下的
    Follow,
}

/// 写入的结果。
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct InsertReport {
    pub text: String,
    pub method: InsertMethod,
    pub verify: Verify,
    /// 被吞了一截、已经用退格删掉
    pub rolled_back: bool,
    /// 写入时出的错（没发出去）
    pub error: Option<String>,
    pub ms: f64,
}

/// 事件。
#[derive(Debug, Clone)]
pub enum Input {
    /// 用户按了一个键（放行了的）
    Key(KeyEvent),
    /// 接受键被吞掉了
    Accept,
    /// 按词接受键被吞掉了
    AcceptWord,
    /// 鼠标点击
    Mouse,
    /// 定时器
    Tick,
    /// 当前输入源
    Ime(InputSource),
    /// 读到的上下文（或者为什么没读）
    Context {
        purpose: Purpose,
        app: Option<AppInfo>,
        read: Result<Field, Skip>,
        secure_input: bool,
    },
    /// 引擎的回答
    Suggested { seq: u64, proposal: Proposal },
    /// 写完了
    Inserted(InsertReport),
}

/// 动作。
#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    Show(Ghost),
    Hide,
    Read(Purpose),
    Prewarm(Request),
    Suggest {
        seq: u64,
        req: Request,
    },
    Cancel,
    Insert {
        text: String,
        /// 写入前光标前的文字（校验用）
        before: String,
        app: String,
    },
    Accepted {
        req: Request,
        text: String,
    },
    /// 把被吞掉的键补发给应用
    Replay(Binding),
}

#[derive(Debug, Clone)]
struct Shown {
    text: String,
    words: Vec<String>,
    confidence: f32,
    /// 显示时光标前的文字
    before: String,
    field_id: u64,
    pid: i64,
    req: Request,
    hide_at: u64,
}

#[derive(Debug, Clone)]
struct Pending {
    seq: u64,
    field: Field,
    wait_ms: Option<u64>,
}

/// 诊断：最近一次的情况（只在内存里）。文字类的字段只在诊断打开时才填。
#[derive(Debug, Clone, Default, Serialize)]
pub struct Diagnostics {
    pub at_ms: u64,
    pub app_name: String,
    pub app_id: String,
    pub pid: i64,
    pub role: String,
    /// 光标前文字的末尾若干字
    pub before_tail: String,
    pub before_chars: usize,
    pub after_has_text: bool,
    /// 光标矩形（x, y, h，屏幕坐标）
    pub caret: Option<(f64, f64, f64)>,
    pub caret_source: Option<String>,
    pub font_size: Option<f64>,
    pub composing: bool,
    /// `marked`（输入框报的）/ `keys`（按键推断）/ `none`
    pub composing_signal: String,
    pub input_source: String,
    pub ime_cjk: bool,
    pub secure_input: bool,
    /// `shown` / `followed` / 不显示的原因代码
    pub outcome: String,
    pub suggestion: Option<String>,
    pub confidence: Option<f32>,
    /// 从最后一个键到开始读上下文
    pub wait_ms: Option<u64>,
    pub read_ms: Option<f64>,
    pub request_ms: Option<f64>,
    pub first_piece_ms: Option<f64>,
    /// 从最后一个键到灰字出现
    pub key_to_show_ms: Option<u64>,
    pub insert: Option<InsertReport>,
    /// 最近几次的结果（只有应用和原因代码）
    pub recent: Vec<Recent>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Recent {
    pub at_ms: u64,
    pub app: String,
    pub outcome: String,
    pub ms: Option<u64>,
}

const RECENT: usize = 10;
const TAIL_CHARS: usize = 20;
const FOLLOW_ATTEMPTS: u32 = 3;

pub struct Controller {
    cfg: Config,
    seq: u64,
    last_key: Option<u64>,
    due: Option<(u64, Purpose)>,
    prewarm_due: Option<u64>,
    last_prewarm: Option<u64>,
    requesting: Option<Pending>,
    shown: Option<Shown>,
    follow: Option<Shown>,
    follow_attempts: u32,
    inserting: Option<(Shown, bool)>,
    /// Esc、点击、方向键之后：直到下一个打字键都不触发
    dismissed: bool,
    tracker: CompositionTracker,
    ime: InputSource,
    retries: u32,
    diag_on: bool,
    diag: Diagnostics,
    diag_dirty: bool,
}

impl Controller {
    pub fn new(cfg: Config) -> Self {
        Self {
            cfg,
            seq: 0,
            last_key: None,
            due: None,
            prewarm_due: None,
            last_prewarm: None,
            requesting: None,
            shown: None,
            follow: None,
            follow_attempts: 0,
            inserting: None,
            dismissed: true,
            tracker: CompositionTracker::default(),
            ime: InputSource::default(),
            retries: 0,
            diag_on: false,
            diag: Diagnostics::default(),
            diag_dirty: false,
        }
    }

    pub fn config(&self) -> &Config {
        &self.cfg
    }

    pub fn set_config(&mut self, cfg: Config) {
        self.cfg = cfg;
    }

    pub fn ime(&self) -> &InputSource {
        &self.ime
    }

    /// 灰字正在显示。
    pub fn showing(&self) -> bool {
        self.shown.is_some()
    }

    /// 诊断开关。关掉时清空已有的内容。
    pub fn set_diagnostics(&mut self, on: bool) {
        self.diag_on = on;
        if !on {
            self.diag = Diagnostics::default();
        }
        self.diag_dirty = true;
    }

    /// 诊断有没有变过（变过就返回一份并清掉标记）。
    pub fn take_diagnostics(&mut self) -> Option<Diagnostics> {
        if !self.diag_dirty || !self.diag_on {
            return None;
        }
        self.diag_dirty = false;
        Some(self.diag.clone())
    }

    /// 下一个要处理的时间点（到时调一次 `handle(now, Input::Tick)`）。
    pub fn next_deadline(&self) -> Option<u64> {
        [
            self.due.map(|d| d.0),
            self.prewarm_due,
            self.shown.as_ref().map(|s| s.hide_at),
        ]
        .into_iter()
        .flatten()
        .min()
    }

    /// 全部收起、什么都不等（关掉、没权限、出错时）。
    pub fn reset(&mut self) -> Vec<Action> {
        let mut out = Vec::new();
        if self.requesting.take().is_some() {
            out.push(Action::Cancel);
        }
        if self.shown.take().is_some() {
            out.push(Action::Hide);
        }
        self.follow = None;
        self.inserting = None;
        self.due = None;
        self.prewarm_due = None;
        self.dismissed = true;
        self.tracker.reset();
        out
    }

    pub fn handle(&mut self, now: u64, input: Input) -> Vec<Action> {
        match input {
            Input::Key(ev) => self.on_key(now, ev),
            Input::Accept => self.on_accept(now, false),
            Input::AcceptWord => self.on_accept(now, true),
            Input::Mouse => {
                self.seq += 1;
                let out = self.reset();
                self.retries = 0;
                out
            }
            Input::Tick => self.on_tick(now),
            Input::Ime(src) => {
                self.ime = src;
                Vec::new()
            }
            Input::Context {
                purpose,
                app,
                read,
                secure_input,
            } => self.on_context(now, purpose, app, read, secure_input),
            Input::Suggested { seq, proposal } => self.on_suggested(now, seq, proposal),
            Input::Inserted(report) => self.on_inserted(now, report),
        }
    }

    fn on_key(&mut self, now: u64, ev: KeyEvent) -> Vec<Action> {
        self.seq += 1;
        self.tracker.on_key(&ev, self.ime.cjk);
        let mut out = Vec::new();
        if self.requesting.take().is_some() {
            out.push(Action::Cancel);
        }
        let was = self.shown.take();
        if was.is_some() {
            out.push(Action::Hide);
        }
        if !ev.is_typing() {
            // 方向键、Esc、快捷键、没有灰字时放行的 Tab：不是在打字，直到下一个打字键都不触发
            self.follow = None;
            self.due = None;
            self.prewarm_due = None;
            self.dismissed = true;
            return out;
        }
        self.dismissed = false;
        self.last_key = Some(now);
        self.retries = 0;
        // 吃前缀：灰字在显示（或刚因为打字收起）时，记下它，读到上下文后比对
        if self.follow.is_none() {
            self.follow = was;
            self.follow_attempts = 0;
        }
        let deleting = matches!(ev.key, Key::Backspace | Key::ForwardDelete);
        if deleting {
            self.follow = None;
        }
        let fast = self.follow.is_some() && ev.text.is_some() && !self.tracker.composing();
        self.due = Some(if fast {
            (now + self.cfg.follow_ms, Purpose::Follow)
        } else {
            (now + self.cfg.pause_ms, Purpose::Suggest)
        });
        if self.prewarm_due.is_none() {
            let earliest = now + self.cfg.prewarm_delay_ms;
            let throttled = self
                .last_prewarm
                .map_or(0, |t| t + self.cfg.prewarm_every_ms);
            self.prewarm_due = Some(earliest.max(throttled));
        }
        out
    }

    fn on_tick(&mut self, now: u64) -> Vec<Action> {
        let mut out = Vec::new();
        if self.shown.as_ref().is_some_and(|s| now >= s.hide_at) {
            // 灰字放太久了：收起
            self.shown = None;
            self.dismissed = true;
            out.push(Action::Hide);
            self.note_outcome(now, "expired", None);
        }
        if let Some((at, purpose)) = self.due {
            if now >= at {
                self.due = None;
                if !self.dismissed {
                    out.push(Action::Read(purpose));
                }
                // 停顿到了就不必再单独预热
                if purpose != Purpose::Follow {
                    self.prewarm_due = None;
                }
                return out;
            }
        }
        if let Some(at) = self.prewarm_due {
            if now >= at {
                self.prewarm_due = None;
                self.last_prewarm = Some(now);
                if !self.dismissed {
                    out.push(Action::Read(Purpose::Prewarm));
                }
            }
        }
        out
    }

    fn request(field: &Field) -> Request {
        Request {
            before: field.before.clone(),
            after: Some(field.after_line.clone()),
            app: (!field.app.id.is_empty()).then(|| field.app.id.clone()),
        }
    }

    fn on_context(
        &mut self,
        now: u64,
        purpose: Purpose,
        app: Option<AppInfo>,
        read: Result<Field, Skip>,
        secure_input: bool,
    ) -> Vec<Action> {
        if self.dismissed && purpose != Purpose::Follow {
            return Vec::new();
        }
        let composing_by_keys = self.tracker.composing();
        if purpose == Purpose::Prewarm {
            return match read {
                Ok(f) if policy::check_field(&f, composing_by_keys).is_ok() => {
                    vec![Action::Prewarm(Self::request(&f))]
                }
                _ => Vec::new(),
            };
        }
        let wait_ms = self.last_key.map(|k| now.saturating_sub(k));
        self.note_read(now, app.as_ref(), &read, secure_input, wait_ms);
        let field = match read {
            Ok(f) => f,
            Err(skip) => {
                self.follow = None;
                self.note_outcome(now, skip.code(), None);
                return Vec::new();
            }
        };
        if let Err(skip) = policy::check_field(&field, composing_by_keys) {
            // 组字时留着「吃前缀」的记录：上屏之后再比对
            if skip != Skip::Composing {
                self.follow = None;
            }
            self.note_outcome(now, skip.code(), None);
            return Vec::new();
        }
        if let Some(fw) = self.follow.take() {
            let same_field = fw.field_id == field.field_id && fw.pid == field.app.pid;
            let v = if same_field {
                super::insert::verify(&fw.before, &field.before, &fw.text)
            } else {
                Verify::Changed
            };
            match v {
                Verify::Partial(k) => {
                    let ghost = Shown {
                        text: fw.text.chars().skip(k).collect(),
                        words: advance_words(&fw.words, k),
                        before: field.before.clone(),
                        ..fw
                    };
                    return self.show(now, ghost, &field, "followed");
                }
                Verify::Unchanged
                    if purpose == Purpose::Follow && self.follow_attempts < FOLLOW_ATTEMPTS =>
                {
                    // 应用还没处理完这个键：稍后再读一次
                    self.follow_attempts += 1;
                    self.follow = Some(fw);
                    self.due = Some((now + self.cfg.follow_ms, Purpose::Follow));
                    return Vec::new();
                }
                // 整段都打完了（Ok）或对不上：走正常的联想
                _ => {}
            }
        }
        if purpose == Purpose::Follow {
            // 吃前缀没成：等正常的停顿
            let at = self.last_key.unwrap_or(now) + self.cfg.pause_ms;
            self.due = Some((at.max(now + 1), Purpose::Suggest));
            return Vec::new();
        }
        let req = Self::request(&field);
        self.requesting = Some(Pending {
            seq: self.seq,
            field,
            wait_ms,
        });
        vec![Action::Suggest { seq: self.seq, req }]
    }

    fn on_suggested(&mut self, now: u64, seq: u64, proposal: Proposal) -> Vec<Action> {
        let Some(p) = self.requesting.take() else {
            return Vec::new();
        };
        if p.seq != seq || seq != self.seq {
            // 过期：用户在请求期间又按了键（正常情况下已经取消了）
            return Vec::new();
        }
        if self.diag_on {
            self.diag.request_ms = Some(proposal.total_ms);
            self.diag.first_piece_ms = proposal.first_piece_ms;
            self.diag.wait_ms = p.wait_ms;
        }
        match proposal.result {
            Ok(offer) => {
                let Offer {
                    text,
                    words,
                    confidence,
                } = offer;
                if text.is_empty() {
                    self.note_outcome(now, HideReason::Empty.code(), None);
                    return Vec::new();
                }
                let shown = Shown {
                    words: if words.is_empty() {
                        vec![text.clone()]
                    } else {
                        words
                    },
                    text,
                    confidence,
                    before: p.field.before.clone(),
                    field_id: p.field.field_id,
                    pid: p.field.app.pid,
                    req: Self::request(&p.field),
                    hide_at: 0,
                };
                self.show(now, shown, &p.field, "shown")
            }
            Err(HideReason::Loading) if self.retries < self.cfg.loading_retries => {
                self.retries += 1;
                self.due = Some((now + self.cfg.loading_retry_ms, Purpose::Suggest));
                self.note_outcome(now, HideReason::Loading.code(), None);
                Vec::new()
            }
            Err(r) => {
                self.note_outcome(now, r.code(), None);
                Vec::new()
            }
        }
    }

    fn show(&mut self, now: u64, mut shown: Shown, field: &Field, outcome: &str) -> Vec<Action> {
        let Some(caret) = field.caret else {
            return Vec::new();
        };
        shown.hide_at = now + self.cfg.visible_ms;
        let ghost = Ghost {
            text: shown.text.clone(),
            caret,
            font_size: font_size(field.font_size, caret.rect.h),
        };
        let key_to_show = self.last_key.map(|k| now.saturating_sub(k));
        if self.diag_on {
            self.diag.suggestion = Some(shown.text.clone());
            self.diag.confidence = Some(shown.confidence);
            self.diag.key_to_show_ms = key_to_show;
        }
        self.note_outcome(now, outcome, key_to_show);
        self.shown = Some(shown);
        vec![Action::Show(ghost)]
    }

    fn on_accept(&mut self, now: u64, word: bool) -> Vec<Action> {
        self.seq += 1;
        let Some(s) = self.shown.take() else {
            // 拦截那边刚好在收起前吞了键：把键还给应用
            let key = if word { self.cfg.word } else { self.cfg.accept };
            return vec![Action::Replay(key)];
        };
        let text = if word {
            s.words.first().cloned().unwrap_or_else(|| s.text.clone())
        } else {
            s.text.clone()
        };
        self.due = None;
        self.prewarm_due = None;
        self.follow = None;
        let out = vec![
            Action::Hide,
            Action::Insert {
                text,
                before: s.before.clone(),
                app: s.req.app.clone().unwrap_or_default(),
            },
        ];
        self.note_outcome(now, if word { "accept_word" } else { "accept" }, None);
        self.inserting = Some((s, word));
        out
    }

    fn on_inserted(&mut self, now: u64, report: InsertReport) -> Vec<Action> {
        let Some((s, word)) = self.inserting.take() else {
            return Vec::new();
        };
        let ok = report.verify == Verify::Ok;
        let text = report.text.clone();
        if self.diag_on {
            self.diag.insert = Some(report.clone());
        }
        self.note_outcome(
            now,
            if ok { "inserted" } else { "insert_failed" },
            Some(report.ms as u64),
        );
        if !ok {
            self.dismissed = true;
            return Vec::new();
        }
        let out = vec![Action::Accepted {
            req: s.req.clone(),
            text: text.clone(),
        }];
        let rest_chars = s.text.chars().count() - text.chars().count().min(s.text.chars().count());
        self.dismissed = false;
        self.last_key = Some(now);
        if word && rest_chars > 0 {
            // 剩下的词在新光标处接着显示：读一次上下文，按「吃前缀」比对
            self.follow = Some(s);
            self.follow_attempts = 0;
            self.due = Some((now + self.cfg.follow_ms, Purpose::Follow));
        } else {
            // 整段接受了：停一下接着出下一段
            self.due = Some((now + self.cfg.pause_ms, Purpose::Suggest));
        }
        out
    }

    // ---- 诊断

    fn note_read(
        &mut self,
        now: u64,
        app: Option<&AppInfo>,
        read: &Result<Field, Skip>,
        secure_input: bool,
        wait_ms: Option<u64>,
    ) {
        if !self.diag_on {
            return;
        }
        let recent = std::mem::take(&mut self.diag.recent);
        let mut d = Diagnostics {
            at_ms: now,
            recent,
            secure_input,
            wait_ms,
            input_source: self.ime.id.clone(),
            ime_cjk: self.ime.cjk,
            ..Default::default()
        };
        let app = match read {
            Ok(f) => Some(&f.app),
            Err(_) => app,
        };
        if let Some(a) = app {
            d.app_name = a.name.clone();
            d.app_id = a.id.clone();
            d.pid = a.pid;
        }
        if let Ok(f) = read {
            d.role = f.role.clone();
            let n = f.before.chars().count();
            d.before_chars = n;
            d.before_tail = f
                .before
                .chars()
                .skip(n.saturating_sub(TAIL_CHARS))
                .collect();
            d.after_has_text = !f.after_line.trim().is_empty();
            d.caret = f.caret.map(|c: Caret| (c.rect.x, c.rect.y, c.rect.h));
            d.caret_source = f.caret.map(|c| c.source.code().to_string());
            d.font_size = f.font_size;
            d.read_ms = Some(f.read_ms);
            let keys = self.tracker.composing();
            d.composing = policy::composing(f, keys);
            d.composing_signal = match f.marked {
                Some(_) => "marked",
                None if keys => "keys",
                None => "none",
            }
            .into();
        }
        self.diag = d;
        self.diag_dirty = true;
    }

    fn note_outcome(&mut self, now: u64, outcome: &str, ms: Option<u64>) {
        if !self.diag_on {
            return;
        }
        self.diag.outcome = outcome.to_string();
        self.diag.recent.insert(
            0,
            Recent {
                at_ms: now,
                app: if self.diag.app_name.is_empty() {
                    self.diag.app_id.clone()
                } else {
                    self.diag.app_name.clone()
                },
                outcome: outcome.to_string(),
                ms,
            },
        );
        self.diag.recent.truncate(RECENT);
        self.diag_dirty = true;
    }
}

/// 灰字的前 `k` 个字被用户打掉（或接受）了，剩下的按词切分：整个被吃掉的词去掉，吃了一半的词留下后半。
pub fn advance_words(words: &[String], k: usize) -> Vec<String> {
    let mut left = k;
    let mut out = Vec::new();
    for w in words {
        let n = w.chars().count();
        if left >= n {
            left -= n;
            continue;
        }
        out.push(w.chars().skip(left).collect());
        left = 0;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::autocomplete::assist::geometry::{CaretSource, Rect};
    use crate::autocomplete::assist::keys::Mods;
    use crate::autocomplete::assist::FieldKind;

    fn app() -> AppInfo {
        AppInfo {
            id: "com.apple.Notes".into(),
            name: "备忘录".into(),
            pid: 42,
        }
    }

    fn field(before: &str) -> Field {
        Field {
            app: app(),
            field_id: 7,
            kind: FieldKind::Text,
            role: "AXTextArea/".into(),
            before: before.into(),
            caret: Some(Caret {
                rect: Rect::new(100.0, 100.0, 0.0, 18.0),
                source: CaretSource::Exact,
            }),
            marked: None,
            read_ms: 2.0,
            ..Default::default()
        }
    }

    fn ctx(purpose: Purpose, before: &str) -> Input {
        Input::Context {
            purpose,
            app: Some(app()),
            read: Ok(field(before)),
            secure_input: false,
        }
    }

    fn typed(c: char) -> Input {
        Input::Key(KeyEvent {
            text: Some(c),
            ..KeyEvent::new(Key::Letter)
        })
    }

    fn offer(text: &str, words: &[&str]) -> Proposal {
        Proposal {
            result: Ok(Offer {
                text: text.into(),
                words: words.iter().map(|w| w.to_string()).collect(),
                confidence: 0.6,
            }),
            total_ms: 50.0,
            first_piece_ms: Some(12.0),
        }
    }

    fn suggest_seq(actions: &[Action]) -> u64 {
        actions
            .iter()
            .find_map(|a| match a {
                Action::Suggest { seq, .. } => Some(*seq),
                _ => None,
            })
            .expect("expected a Suggest action")
    }

    /// 打一个字、停顿、读到 `before`，返回请求的序号。
    fn type_and_pause(c: &mut Controller, t: &mut u64, before: &str) -> u64 {
        c.handle(*t, typed('x'));
        *t += c.config().pause_ms;
        let a = c.handle(*t, Input::Tick);
        assert!(a.contains(&Action::Read(Purpose::Suggest)), "{a:?}");
        let a = c.handle(*t, ctx(Purpose::Suggest, before));
        suggest_seq(&a)
    }

    fn shown_text(actions: &[Action]) -> Option<String> {
        actions.iter().find_map(|a| match a {
            Action::Show(g) => Some(g.text.clone()),
            _ => None,
        })
    }

    fn ctl() -> Controller {
        let mut c = Controller::new(Config::default());
        c.set_diagnostics(true);
        c
    }

    #[test]
    fn pause_then_show() {
        let mut c = ctl();
        let mut t = 1000;
        c.handle(t, typed('x'));
        // 停顿还没到：只有预热
        t += 50;
        let a = c.handle(t, Input::Tick);
        assert_eq!(a, vec![Action::Read(Purpose::Prewarm)]);
        let a = c.handle(t, ctx(Purpose::Prewarm, "附件是本月的工作总结，请您"));
        assert!(matches!(a.as_slice(), [Action::Prewarm(_)]));
        t += 150;
        assert_eq!(c.next_deadline(), Some(1200));
        let a = c.handle(t, Input::Tick);
        assert_eq!(a, vec![Action::Read(Purpose::Suggest)]);
        let a = c.handle(t, ctx(Purpose::Suggest, "附件是本月的工作总结，请您"));
        let seq = suggest_seq(&a);
        let a = c.handle(
            t + 50,
            Input::Suggested {
                seq,
                proposal: offer("审阅。", &["审阅", "。"]),
            },
        );
        assert_eq!(shown_text(&a).as_deref(), Some("审阅。"));
        assert!(c.showing());
        let d = c.take_diagnostics().unwrap();
        assert_eq!(d.outcome, "shown");
        assert_eq!(d.app_id, "com.apple.Notes");
        assert_eq!(d.key_to_show_ms, Some(250));
        assert_eq!(d.request_ms, Some(50.0));
        assert!(d.before_tail.ends_with("请您"));
    }

    #[test]
    fn typing_cancels_request_and_stale_result_is_dropped() {
        let mut c = ctl();
        let mut t = 0;
        let seq = type_and_pause(&mut c, &mut t, "你好");
        let a = c.handle(t + 10, typed('a'));
        assert_eq!(a, vec![Action::Cancel]);
        let a = c.handle(
            t + 20,
            Input::Suggested {
                seq,
                proposal: offer("世界", &[]),
            },
        );
        assert!(a.is_empty());
        assert!(!c.showing());
    }

    #[test]
    fn accept_inserts_everything_and_then_continues() {
        let mut c = ctl();
        let mut t = 0;
        let seq = type_and_pause(&mut c, &mut t, "今天天气");
        c.handle(
            t,
            Input::Suggested {
                seq,
                proposal: offer("很好，", &["很", "好，"]),
            },
        );
        let a = c.handle(t + 500, Input::Accept);
        assert_eq!(
            a,
            vec![
                Action::Hide,
                Action::Insert {
                    text: "很好，".into(),
                    before: "今天天气".into(),
                    app: "com.apple.Notes".into(),
                }
            ]
        );
        let a = c.handle(
            t + 520,
            Input::Inserted(InsertReport {
                text: "很好，".into(),
                method: InsertMethod::Keys,
                verify: Verify::Ok,
                rolled_back: false,
                error: None,
                ms: 20.0,
            }),
        );
        assert!(matches!(&a[..], [Action::Accepted { text, .. }] if text == "很好，"));
        // 停一下接着出下一段
        assert_eq!(c.next_deadline(), Some(t + 520 + 200));
    }

    #[test]
    fn word_accept_keeps_the_rest_without_a_new_request() {
        let mut c = ctl();
        let mut t = 0;
        let seq = type_and_pause(&mut c, &mut t, "我晚上");
        c.handle(
            t,
            Input::Suggested {
                seq,
                proposal: offer("回去看一下", &["回去", "看", "一下"]),
            },
        );
        let a = c.handle(t + 300, Input::AcceptWord);
        assert!(a.contains(&Action::Insert {
            text: "回去".into(),
            before: "我晚上".into(),
            app: "com.apple.Notes".into(),
        }));
        let a = c.handle(
            t + 320,
            Input::Inserted(InsertReport {
                text: "回去".into(),
                method: InsertMethod::Keys,
                verify: Verify::Ok,
                rolled_back: false,
                error: None,
                ms: 10.0,
            }),
        );
        assert!(matches!(&a[..], [Action::Accepted { .. }]));
        let a = c.handle(t + 350, Input::Tick);
        assert_eq!(a, vec![Action::Read(Purpose::Follow)]);
        let a = c.handle(t + 350, ctx(Purpose::Follow, "我晚上回去"));
        assert_eq!(shown_text(&a).as_deref(), Some("看一下"));
        // 再接受一个词就是「看」
        let a = c.handle(t + 400, Input::AcceptWord);
        assert!(a
            .iter()
            .any(|x| matches!(x, Action::Insert { text, .. } if text == "看")));
    }

    #[test]
    fn typing_the_suggestion_eats_the_prefix() {
        let mut c = ctl();
        let mut t = 0;
        let seq = type_and_pause(&mut c, &mut t, "today is");
        c.handle(
            t,
            Input::Suggested {
                seq,
                proposal: offer(" sunny", &[" sunny"]),
            },
        );
        // 照着灰字打了一个空格：先收起，30 ms 后读上下文
        let a = c.handle(t + 100, typed(' '));
        assert_eq!(a, vec![Action::Hide]);
        assert_eq!(c.next_deadline(), Some(t + 130));
        let a = c.handle(t + 130, Input::Tick);
        assert_eq!(a, vec![Action::Read(Purpose::Follow)]);
        let a = c.handle(t + 130, ctx(Purpose::Follow, "today is "));
        assert_eq!(shown_text(&a).as_deref(), Some("sunny"));
        // 没有新的请求
        assert!(!a.iter().any(|x| matches!(x, Action::Suggest { .. })));
        // 再打「s」
        c.handle(t + 200, typed('s'));
        c.handle(t + 230, Input::Tick);
        let a = c.handle(t + 230, ctx(Purpose::Follow, "today is s"));
        assert_eq!(shown_text(&a).as_deref(), Some("unny"));
        assert_eq!(c.take_diagnostics().unwrap().outcome, "followed");
    }

    #[test]
    fn typing_something_else_falls_back_to_a_new_request() {
        let mut c = ctl();
        let mut t = 0;
        let seq = type_and_pause(&mut c, &mut t, "today is");
        c.handle(
            t,
            Input::Suggested {
                seq,
                proposal: offer(" sunny", &[]),
            },
        );
        c.handle(t + 100, typed('!'));
        c.handle(t + 130, Input::Tick);
        let a = c.handle(t + 130, ctx(Purpose::Follow, "today is!"));
        assert!(a.is_empty());
        // 等到正常的停顿再请求（中间只有预热）
        let a = c.handle(t + 299, Input::Tick);
        assert!(!a.contains(&Action::Read(Purpose::Suggest)));
        let a = c.handle(t + 300, Input::Tick);
        assert!(a.contains(&Action::Read(Purpose::Suggest)));
        let a = c.handle(t + 300, ctx(Purpose::Suggest, "today is!"));
        suggest_seq(&a);
    }

    #[test]
    fn follow_retries_when_the_app_is_slow() {
        let mut c = ctl();
        let mut t = 0;
        let seq = type_and_pause(&mut c, &mut t, "ab");
        c.handle(
            t,
            Input::Suggested {
                seq,
                proposal: offer("cde", &[]),
            },
        );
        c.handle(t + 10, typed('c'));
        c.handle(t + 40, Input::Tick);
        // 应用还没把「c」写进去
        let a = c.handle(t + 40, ctx(Purpose::Follow, "ab"));
        assert!(a.is_empty());
        let a = c.handle(t + 70, Input::Tick);
        assert!(a.contains(&Action::Read(Purpose::Follow)));
        let a = c.handle(t + 70, ctx(Purpose::Follow, "abc"));
        assert_eq!(shown_text(&a).as_deref(), Some("de"));
    }

    #[test]
    fn escape_click_and_navigation_dismiss() {
        for input in [
            Input::Key(KeyEvent::new(Key::Escape)),
            Input::Key(KeyEvent::new(Key::Left)),
            Input::Key(KeyEvent {
                mods: Mods {
                    cmd: true,
                    ..Mods::NONE
                },
                ..KeyEvent::new(Key::Letter)
            }),
            Input::Mouse,
        ] {
            let mut c = ctl();
            let mut t = 0;
            let seq = type_and_pause(&mut c, &mut t, "你好");
            c.handle(
                t,
                Input::Suggested {
                    seq,
                    proposal: offer("世界", &[]),
                },
            );
            let a = c.handle(t + 10, input);
            assert!(a.contains(&Action::Hide));
            assert!(!c.showing());
            // 之后不会自己再触发
            assert_eq!(c.next_deadline(), None);
        }
    }

    #[test]
    fn accept_without_a_ghost_gives_the_key_back() {
        let mut c = ctl();
        assert_eq!(
            c.handle(0, Input::Accept),
            vec![Action::Replay(Binding::Tab)]
        );
        assert_eq!(
            c.handle(0, Input::AcceptWord),
            vec![Action::Replay(Binding::AltRight)]
        );
    }

    #[test]
    fn ghost_expires() {
        let mut c = ctl();
        let mut t = 0;
        let seq = type_and_pause(&mut c, &mut t, "你好");
        c.handle(
            t,
            Input::Suggested {
                seq,
                proposal: offer("世界", &[]),
            },
        );
        let deadline = c.next_deadline().unwrap();
        assert_eq!(deadline, t + 15_000);
        let a = c.handle(deadline, Input::Tick);
        assert_eq!(a, vec![Action::Hide]);
        assert!(!c.showing());
        assert_eq!(c.next_deadline(), None);
    }

    #[test]
    fn skips_are_reported_and_nothing_is_requested() {
        let mut c = ctl();
        let mut t = 0;
        c.handle(t, typed('x'));
        t += 200;
        c.handle(t, Input::Tick);
        let a = c.handle(
            t,
            Input::Context {
                purpose: Purpose::Suggest,
                app: Some(app()),
                read: Err(Skip::DevApp),
                secure_input: false,
            },
        );
        assert!(a.is_empty());
        assert_eq!(c.take_diagnostics().unwrap().outcome, "dev_app");
        // 输入框有选区
        c.handle(t + 10, typed('y'));
        c.handle(t + 210, Input::Tick);
        let sel = Field {
            selection_len: 2,
            ..field("abc")
        };
        let a = c.handle(
            t + 210,
            Input::Context {
                purpose: Purpose::Suggest,
                app: None,
                read: Ok(sel),
                secure_input: false,
            },
        );
        assert!(a.is_empty());
        assert_eq!(c.take_diagnostics().unwrap().outcome, "selection");
    }

    #[test]
    fn composing_with_chinese_ime_blocks_until_commit() {
        let mut c = ctl();
        c.handle(
            0,
            Input::Ime(InputSource {
                id: "com.apple.inputmethod.SCIM.ITABC".into(),
                cjk: true,
            }),
        );
        c.handle(0, typed('n'));
        c.handle(10, typed('i'));
        c.handle(210, Input::Tick);
        let a = c.handle(210, ctx(Purpose::Suggest, "你好"));
        assert!(a.is_empty());
        let d = c.take_diagnostics().unwrap();
        assert_eq!(d.outcome, "composing");
        assert_eq!(d.composing_signal, "keys");
        // 空格上屏后停顿：照常请求
        c.handle(300, Input::Key(KeyEvent::new(Key::Space)));
        c.handle(500, Input::Tick);
        let a = c.handle(500, ctx(Purpose::Suggest, "你好你"));
        suggest_seq(&a);
    }

    #[test]
    fn loading_is_retried_a_few_times() {
        let mut c = ctl();
        let mut t = 0;
        let seq = type_and_pause(&mut c, &mut t, "你好");
        let loading = Proposal {
            result: Err(HideReason::Loading),
            total_ms: 1.0,
            first_piece_ms: None,
        };
        c.handle(
            t,
            Input::Suggested {
                seq,
                proposal: loading.clone(),
            },
        );
        assert_eq!(c.next_deadline(), Some(t + 500));
        let mut retries = 0;
        loop {
            t = match c.next_deadline() {
                Some(d) => d,
                None => break,
            };
            let a = c.handle(t, Input::Tick);
            if !a.contains(&Action::Read(Purpose::Suggest)) {
                break;
            }
            let a = c.handle(t, ctx(Purpose::Suggest, "你好"));
            let seq = suggest_seq(&a);
            c.handle(
                t,
                Input::Suggested {
                    seq,
                    proposal: loading.clone(),
                },
            );
            retries += 1;
            assert!(retries < 10);
        }
        assert_eq!(retries, 4);
    }

    #[test]
    fn insert_failure_is_not_retried() {
        let mut c = ctl();
        let mut t = 0;
        let seq = type_and_pause(&mut c, &mut t, "abc");
        c.handle(
            t,
            Input::Suggested {
                seq,
                proposal: offer("def", &[]),
            },
        );
        c.handle(t + 10, Input::Accept);
        let a = c.handle(
            t + 30,
            Input::Inserted(InsertReport {
                text: "def".into(),
                method: InsertMethod::Paste,
                verify: Verify::Partial(1),
                rolled_back: true,
                error: None,
                ms: 400.0,
            }),
        );
        assert!(a.is_empty());
        assert_eq!(c.next_deadline(), None);
        let d = c.take_diagnostics().unwrap();
        assert_eq!(d.outcome, "insert_failed");
        assert_eq!(d.insert.unwrap().verify, Verify::Partial(1));
    }

    #[test]
    fn switching_fields_never_reuses_a_ghost() {
        let mut c = ctl();
        let mut t = 0;
        let seq = type_and_pause(&mut c, &mut t, "today is");
        c.handle(
            t,
            Input::Suggested {
                seq,
                proposal: offer(" sunny", &[]),
            },
        );
        c.handle(t + 10, typed(' '));
        c.handle(t + 40, Input::Tick);
        let other = Field {
            field_id: 8,
            ..field("today is ")
        };
        let a = c.handle(
            t + 40,
            Input::Context {
                purpose: Purpose::Follow,
                app: None,
                read: Ok(other),
                secure_input: false,
            },
        );
        assert!(shown_text(&a).is_none());
    }

    #[test]
    fn diagnostics_off_keeps_no_text() {
        let mut c = Controller::new(Config::default());
        let mut t = 0;
        let seq = type_and_pause(&mut c, &mut t, "秘密内容");
        c.handle(
            t,
            Input::Suggested {
                seq,
                proposal: offer("不要记", &[]),
            },
        );
        assert!(c.take_diagnostics().is_none());
        assert!(c.diag.before_tail.is_empty());
        assert!(c.diag.suggestion.is_none());
        c.set_diagnostics(true);
        c.set_diagnostics(false);
        assert!(c.take_diagnostics().is_none());
    }

    #[test]
    fn words_advance() {
        let w: Vec<String> = ["回去", "看", "一下"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert_eq!(advance_words(&w, 0), w);
        assert_eq!(advance_words(&w, 2), vec!["看", "一下"]);
        assert_eq!(advance_words(&w, 1), vec!["去", "看", "一下"]);
        assert!(advance_words(&w, 5).is_empty());
        assert!(advance_words(&w, 9).is_empty());
    }
}
