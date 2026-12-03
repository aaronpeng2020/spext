//! 工作线程：把状态机、四个平台 trait 和续写引擎串起来。
//!
//! 线程：
//! - **拦截线程**（平台的）：每个按键调 [`KeySink`]，它只读写 [`Gate`] 的原子量、往通道里发一个事件；
//! - **工作线程**（这里）：状态机、停顿计时、读输入框、写入和校验、每 5 秒查一次权限；
//! - **请求线程**（这里）：调引擎的 `suggest`（阻塞几十毫秒），结果作为事件发回工作线程。
//!
//! 安全：工作线程 panic 时接住，收起灰字、清掉 Gate、拆掉拦截；即使没接住，Gate 的截止时间一过拦截也不再
//! 吞任何键（见 [`super::keys`]）。

use super::control::{Action, Config, Controller, Diagnostics, Input, InsertReport, Purpose};
use super::insert::{self, Verify};
use super::keys::{Decision, Gate, KeyEvent};
use super::policy::{self, Skip};
use super::{Completer, ContextReader, GhostView, KeyInterceptor, Request, TextWriter};
use serde::Serialize;
use std::collections::VecDeque;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// 多久查一次权限（只查不弹）。
const PERMISSION_POLL_MS: u64 = 5_000;
/// 拦截建不起来时多久再试。
const TAP_RETRY_MS: u64 = 30_000;
/// 写入后最多等多久看到字出现。
const VERIFY_MS: u64 = 400;
const VERIFY_STEP_MS: u64 = 25;
/// 按键时最多多久读一次输入源。
const IME_REFRESH_MS: u64 = 250;

// 按键事件最常见，装箱会让拦截回调每个键都分配一次内存，所以不装箱
#[allow(clippy::large_enum_variant)]
enum Msg {
    Input(Input),
    Config(Box<Config>),
    Diag(bool),
    Stop,
}

/// 交给拦截线程的东西：每个按键调一次它的方法，按返回值吞或放。方法里只有原子操作和一次通道发送。
#[derive(Clone)]
pub struct KeySink {
    gate: Arc<Gate>,
    tx: Sender<Msg>,
}

impl KeySink {
    /// 按下。返回 `true` 表示吞掉。
    pub fn key_down(&self, ev: &KeyEvent) -> bool {
        if ev.synthetic {
            return false;
        }
        let d = self.gate.on_down(ev);
        let input = match d {
            Decision::Accept => Input::Accept,
            Decision::AcceptWord => Input::AcceptWord,
            Decision::Swallow => return true,
            Decision::Pass => Input::Key(*ev),
        };
        let _ = self.tx.send(Msg::Input(input));
        d.swallowed()
    }

    /// 抬起。返回 `true` 表示吞掉（只有刚被吞掉的那次按下对应的抬起）。
    pub fn key_up(&self, code: u32) -> bool {
        self.gate.on_up(code).swallowed()
    }

    /// 鼠标按下：光标可能移走了。
    pub fn mouse_down(&self) {
        let _ = self.tx.send(Msg::Input(Input::Mouse));
    }

    /// 系统停用过拦截又被我们重新打开：这期间可能漏了抬起，忘掉吞过的键。
    pub fn reenabled(&self) {
        self.gate.forget_swallowed();
    }
}

/// 运行状态。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case", tag = "state", content = "detail")]
pub enum Status {
    Starting,
    /// 没有权限（macOS：辅助功能）
    NoPermission,
    /// 拦截建不起来
    TapFailed(String),
    Running,
    Stopped,
    /// 工作线程出了意外，已经收起并拆掉拦截
    Crashed,
}

/// 平台的四件事。
pub struct Platform {
    pub reader: Box<dyn ContextReader>,
    pub ghost: Box<dyn GhostView>,
    pub interceptor: Box<dyn KeyInterceptor>,
    pub writer: Box<dyn TextWriter>,
}

/// 应用里的东西（闭包，测试里换成假的；不持有 Tauri 的对象）。
pub struct Hooks {
    pub completer: Arc<dyn Completer>,
    /// 正在录音
    pub recording: Box<dyn Fn() -> bool + Send>,
    /// 有权限（只查不弹）
    pub permitted: Box<dyn Fn() -> bool + Send>,
    /// 自己的进程号（自己的窗口不工作）
    pub own_pid: i64,
}

#[derive(Default)]
struct Shared {
    status: Mutex<Option<Status>>,
    diag: Mutex<Option<Diagnostics>>,
}

impl Shared {
    fn set_status(&self, s: Status) {
        if let Ok(mut g) = self.status.lock() {
            *g = Some(s);
        }
    }
}

/// 正在运行的联想（停止：[`Assist::stop`] 或 drop）。
pub struct Assist {
    tx: Sender<Msg>,
    gate: Arc<Gate>,
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl Assist {
    pub fn set_config(&self, cfg: Config) {
        let _ = self.tx.send(Msg::Config(Box::new(cfg)));
    }

    /// 诊断开关。关掉时清空。
    pub fn set_diagnostics(&self, on: bool) {
        if !on {
            if let Ok(mut d) = self.shared.diag.lock() {
                *d = None;
            }
        }
        let _ = self.tx.send(Msg::Diag(on));
    }

    pub fn diagnostics(&self) -> Option<Diagnostics> {
        self.shared.diag.lock().ok().and_then(|d| d.clone())
    }

    pub fn status(&self) -> Status {
        self.shared
            .status
            .lock()
            .ok()
            .and_then(|s| s.clone())
            .unwrap_or(Status::Starting)
    }

    /// 停止：收起灰字、拆掉拦截，等工作线程退出。
    pub fn stop(mut self) {
        self.shutdown();
    }

    fn shutdown(&mut self) {
        self.gate.disarm();
        let _ = self.tx.send(Msg::Stop);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Drop for Assist {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// 启动工作线程。拦截在有权限时由工作线程建。
pub fn start(platform: Platform, hooks: Hooks, cfg: Config) -> Assist {
    let gate = Arc::new(Gate::new());
    let shared = Arc::new(Shared::default());
    shared.set_status(Status::Starting);
    let (tx, rx) = channel::<Msg>();
    let (sugg_tx, sugg_rx) = channel::<(u64, Request)>();
    spawn_suggest_thread(hooks.completer.clone(), sugg_rx, tx.clone());
    let mut worker = Worker {
        p: platform,
        h: hooks,
        ctl: Controller::new(cfg),
        gate: gate.clone(),
        tx: tx.clone(),
        sugg_tx,
        shared: shared.clone(),
        tap_on: false,
        next_check: 0,
        retry_tap_at: 0,
        last_ime: None,
    };
    let shared2 = shared.clone();
    let gate2 = gate.clone();
    let thread = std::thread::Builder::new()
        .name("spext-assist".into())
        .spawn(move || {
            let r = catch_unwind(AssertUnwindSafe(|| worker.run(&rx)));
            gate2.disarm();
            let _ = catch_unwind(AssertUnwindSafe(|| worker.shutdown()));
            shared2.set_status(if r.is_err() {
                Status::Crashed
            } else {
                Status::Stopped
            });
        })
        .ok();
    if thread.is_none() {
        shared.set_status(Status::Crashed);
    }
    Assist {
        tx,
        gate,
        shared,
        thread,
    }
}

fn spawn_suggest_thread(
    completer: Arc<dyn Completer>,
    rx: Receiver<(u64, Request)>,
    tx: Sender<Msg>,
) {
    std::thread::Builder::new()
        .name("spext-assist-suggest".into())
        .spawn(move || {
            while let Ok(mut job) = rx.recv() {
                // 只做最新的一个
                while let Ok(newer) = rx.try_recv() {
                    job = newer;
                }
                let (seq, req) = job;
                let Ok(proposal) = catch_unwind(AssertUnwindSafe(|| completer.suggest(&req)))
                else {
                    continue;
                };
                if tx
                    .send(Msg::Input(Input::Suggested { seq, proposal }))
                    .is_err()
                {
                    break;
                }
            }
        })
        .ok();
}

struct Worker {
    p: Platform,
    h: Hooks,
    ctl: Controller,
    gate: Arc<Gate>,
    tx: Sender<Msg>,
    sugg_tx: Sender<(u64, Request)>,
    shared: Arc<Shared>,
    tap_on: bool,
    next_check: u64,
    retry_tap_at: u64,
    last_ime: Option<u64>,
}

impl Worker {
    fn run(&mut self, rx: &Receiver<Msg>) {
        self.p.reader.configure(self.ctl.config());
        loop {
            let now = self.gate.now_ms();
            if now >= self.next_check {
                self.check_permission(now);
            }
            let deadline = self
                .ctl
                .next_deadline()
                .map_or(self.next_check, |d| d.min(self.next_check));
            let wait = Duration::from_millis(deadline.saturating_sub(now));
            let msg = match rx.recv_timeout(wait) {
                Ok(m) => m,
                Err(RecvTimeoutError::Timeout) => Msg::Input(Input::Tick),
                Err(RecvTimeoutError::Disconnected) => return,
            };
            match msg {
                Msg::Stop => return,
                Msg::Config(c) => {
                    self.p.reader.configure(&c);
                    self.ctl.set_config(*c);
                }
                Msg::Diag(on) => {
                    self.ctl.set_diagnostics(on);
                    if !on {
                        if let Ok(mut d) = self.shared.diag.lock() {
                            *d = None;
                        }
                    }
                }
                Msg::Input(input) => {
                    if !self.tap_on {
                        continue;
                    }
                    if matches!(input, Input::Key(_)) {
                        self.refresh_ime();
                    }
                    let now = self.gate.now_ms();
                    let actions = self.ctl.handle(now, input);
                    self.exec(actions);
                }
            }
            if let Some(d) = self.ctl.take_diagnostics() {
                if let Ok(mut g) = self.shared.diag.lock() {
                    *g = Some(d);
                }
            }
        }
    }

    fn check_permission(&mut self, now: u64) {
        self.next_check = now + PERMISSION_POLL_MS;
        let ok = (self.h.permitted)();
        if !ok {
            if self.tap_on {
                self.stop_tap();
            }
            self.shared.set_status(Status::NoPermission);
            return;
        }
        if self.tap_on {
            self.p.interceptor.maintain();
            return;
        }
        if now < self.retry_tap_at {
            return;
        }
        let sink = KeySink {
            gate: self.gate.clone(),
            tx: self.tx.clone(),
        };
        match self.p.interceptor.start(sink) {
            Ok(()) => {
                self.tap_on = true;
                self.shared.set_status(Status::Running);
            }
            Err(e) => {
                self.retry_tap_at = now + TAP_RETRY_MS;
                self.shared.set_status(Status::TapFailed(e));
            }
        }
    }

    fn stop_tap(&mut self) {
        let actions = self.ctl.reset();
        self.exec(actions);
        self.gate.disarm();
        self.p.interceptor.stop();
        self.tap_on = false;
    }

    fn shutdown(&mut self) {
        // 最要紧的先做：不再吞键、拆掉拦截
        self.gate.disarm();
        if self.tap_on {
            self.tap_on = false;
            self.p.interceptor.stop();
        }
        self.p.ghost.hide();
        self.h.completer.cancel();
        self.p.reader.shutdown();
        if let Ok(mut d) = self.shared.diag.lock() {
            *d = None;
        }
    }

    fn refresh_ime(&mut self) {
        let now = self.gate.now_ms();
        if self
            .last_ime
            .is_some_and(|t| now.saturating_sub(t) < IME_REFRESH_MS)
        {
            return;
        }
        self.last_ime = Some(now);
        let src = self.p.reader.input_source();
        self.ctl.handle(now, Input::Ime(src));
    }

    fn exec(&mut self, actions: Vec<Action>) {
        let mut queue: VecDeque<Action> = actions.into();
        // 每个动作最多引出一个事件，事件再引出几个动作；正常几步就完，设个上限防万一
        let mut budget = 64;
        while let Some(a) = queue.pop_front() {
            budget -= 1;
            if budget == 0 {
                break;
            }
            let next = match a {
                Action::Show(g) => {
                    self.p.ghost.show(&g);
                    let c = self.ctl.config();
                    self.gate
                        .arm(c.accept, c.word, self.gate.now_ms() + c.visible_ms);
                    None
                }
                Action::Hide => {
                    self.gate.disarm();
                    self.p.ghost.hide();
                    None
                }
                Action::Read(purpose) => Some(self.read(purpose)),
                Action::Prewarm(req) => {
                    self.h.completer.prewarm(&req);
                    None
                }
                Action::Suggest { seq, req } => {
                    let _ = self.sugg_tx.send((seq, req));
                    None
                }
                Action::Cancel => {
                    self.h.completer.cancel();
                    None
                }
                Action::Insert { text, before, app } => {
                    Some(Input::Inserted(self.insert(&text, &before, &app)))
                }
                Action::Accepted { req, text } => {
                    self.h.completer.accepted(&req, &text);
                    None
                }
                Action::Replay(key) => {
                    let _ = self.p.writer.press(key);
                    None
                }
            };
            if let Some(input) = next {
                let now = self.gate.now_ms();
                queue.extend(self.ctl.handle(now, input));
            }
        }
    }

    /// 读上下文：先查录音、安全输入、应用（黑名单里的应用连文字都不读），再读输入框。
    fn read(&mut self, purpose: Purpose) -> Input {
        let secure_input = self.p.reader.secure_input();
        let done = |app, read| Input::Context {
            purpose,
            app,
            read,
            secure_input,
        };
        if (self.h.recording)() {
            return done(None, Err(Skip::Recording));
        }
        if secure_input {
            return done(None, Err(Skip::SecureInput));
        }
        let Some(app) = self.p.reader.focused_app() else {
            return done(None, Err(Skip::NoFocus));
        };
        let cfg = self.ctl.config();
        if let Err(skip) = policy::check_app(&app, self.h.own_pid, &cfg.apps) {
            return done(Some(app), Err(skip));
        }
        let max = cfg.max_before;
        let read = self.p.reader.read_field(max).map(|mut f| {
            f.app = app.clone();
            f
        });
        done(Some(app), read)
    }

    /// 写入并校验。失败不重试；只写进去一截时用退格删掉这一截。
    fn insert(&mut self, text: &str, before: &str, app: &str) -> InsertReport {
        let t0 = Instant::now();
        let ime = self.p.reader.input_source();
        let cfg = self.ctl.config();
        let method = insert::choose(ime.cjk && cfg.paste_when_cjk, app, &cfg.paste_apps);
        let mut report = InsertReport {
            text: text.to_string(),
            method,
            verify: Verify::Unchanged,
            rolled_back: false,
            error: None,
            ms: 0.0,
        };
        if let Err(e) = self.p.writer.insert(text, method) {
            report.error = Some(e);
            report.ms = t0.elapsed().as_secs_f64() * 1000.0;
            return report;
        }
        let max = self.ctl.config().max_before;
        let deadline = t0 + Duration::from_millis(VERIFY_MS);
        loop {
            std::thread::sleep(Duration::from_millis(VERIFY_STEP_MS));
            if let Ok(f) = self.p.reader.read_field(max) {
                report.verify = insert::verify(before, &f.before, text);
            }
            match report.verify {
                Verify::Ok | Verify::Changed => break,
                // 没变化、或者只写进去一截：应用可能还在处理，等到时间
                Verify::Unchanged | Verify::Partial(_) => {
                    if Instant::now() >= deadline {
                        break;
                    }
                }
            }
        }
        if let Verify::Partial(k) = report.verify {
            match self.p.writer.delete_backward(k) {
                Ok(()) => report.rolled_back = true,
                Err(e) => report.error = Some(e),
            }
        }
        report.ms = t0.elapsed().as_secs_f64() * 1000.0;
        report
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::autocomplete::assist::geometry::{Caret, CaretSource, Rect};
    use crate::autocomplete::assist::keys::{Binding, Key};
    use crate::autocomplete::assist::{
        AppInfo, Field, FieldKind, Ghost, InputSource, InsertMethod, Offer, Proposal,
    };
    use crate::autocomplete::HideReason;

    /// 假的「应用」：一个输入框，读写都在这里。
    #[derive(Default)]
    struct World {
        app_id: String,
        before: String,
        cjk: bool,
        reads: usize,
        /// 写入时只写进去前几个字（模拟被输入法吞掉）
        swallow_after: Option<usize>,
        shows: Vec<String>,
        hides: usize,
        sink: Option<KeySink>,
        tap_starts: usize,
        tap_stops: usize,
        tap_fails: bool,
        methods: Vec<InsertMethod>,
        presses: Vec<Binding>,
        accepted: Vec<String>,
        prewarms: usize,
        cancels: usize,
        offer: Option<String>,
        panic_on_read: bool,
    }

    type W = Arc<Mutex<World>>;

    struct Reader(W);
    impl ContextReader for Reader {
        fn focused_app(&mut self) -> Option<AppInfo> {
            let w = self.0.lock().unwrap();
            Some(AppInfo {
                id: w.app_id.clone(),
                name: "Test".into(),
                pid: 7,
            })
        }
        fn read_field(&mut self, _max: usize) -> Result<Field, Skip> {
            // 先放开锁再 panic，免得把锁毒掉
            if self.0.lock().unwrap().panic_on_read {
                panic!("reader exploded");
            }
            let mut w = self.0.lock().unwrap();
            w.reads += 1;
            Ok(Field {
                field_id: 1,
                kind: FieldKind::Text,
                before: w.before.clone(),
                caret: Some(Caret {
                    rect: Rect::new(10.0, 10.0, 0.0, 18.0),
                    source: CaretSource::Exact,
                }),
                ..Default::default()
            })
        }
        fn input_source(&mut self) -> InputSource {
            InputSource {
                id: "test".into(),
                cjk: self.0.lock().unwrap().cjk,
            }
        }
        fn secure_input(&mut self) -> bool {
            false
        }
    }

    struct View(W);
    impl GhostView for View {
        fn show(&mut self, g: &Ghost) {
            self.0.lock().unwrap().shows.push(g.text.clone());
        }
        fn hide(&mut self) {
            self.0.lock().unwrap().hides += 1;
        }
    }

    struct Tap(W);
    impl KeyInterceptor for Tap {
        fn start(&mut self, sink: KeySink) -> Result<(), String> {
            let mut w = self.0.lock().unwrap();
            if w.tap_fails {
                return Err("no tap".into());
            }
            w.tap_starts += 1;
            w.sink = Some(sink);
            Ok(())
        }
        fn stop(&mut self) {
            let mut w = self.0.lock().unwrap();
            w.tap_stops += 1;
            w.sink = None;
        }
    }

    struct Writer(W);
    impl TextWriter for Writer {
        fn insert(&mut self, text: &str, method: InsertMethod) -> Result<(), String> {
            let mut w = self.0.lock().unwrap();
            w.methods.push(method);
            let n = w.swallow_after.unwrap_or(usize::MAX);
            let part: String = text.chars().take(n).collect();
            w.before.push_str(&part);
            Ok(())
        }
        fn delete_backward(&mut self, chars: usize) -> Result<(), String> {
            let mut w = self.0.lock().unwrap();
            let keep = w.before.chars().count().saturating_sub(chars);
            w.before = w.before.chars().take(keep).collect();
            Ok(())
        }
        fn press(&mut self, key: Binding) -> Result<(), String> {
            self.0.lock().unwrap().presses.push(key);
            Ok(())
        }
    }

    struct Engine(W);
    impl Completer for Engine {
        fn prewarm(&self, _req: &Request) {
            self.0.lock().unwrap().prewarms += 1;
        }
        fn suggest(&self, _req: &Request) -> Proposal {
            // 只给一次：接受后自动出下一段时不再有联想，测试才确定
            let offer = self.0.lock().unwrap().offer.take();
            Proposal {
                result: offer
                    .map(|t| Offer {
                        words: vec![t.clone()],
                        text: t,
                        confidence: 0.5,
                    })
                    .ok_or(HideReason::LowConfidence),
                total_ms: 1.0,
                first_piece_ms: None,
            }
        }
        fn cancel(&self) {
            self.0.lock().unwrap().cancels += 1;
        }
        fn accepted(&self, _req: &Request, text: &str) {
            self.0.lock().unwrap().accepted.push(text.to_string());
        }
    }

    fn world(before: &str, offer: Option<&str>) -> W {
        Arc::new(Mutex::new(World {
            app_id: "com.apple.Notes".into(),
            before: before.into(),
            offer: offer.map(String::from),
            ..Default::default()
        }))
    }

    fn launch(w: &W, permitted: bool) -> Assist {
        launch_with(
            w,
            permitted,
            Config {
                pause_ms: 60,
                ..Config::default()
            },
        )
    }

    fn launch_with(w: &W, permitted: bool, cfg: Config) -> Assist {
        let p = Platform {
            reader: Box::new(Reader(w.clone())),
            ghost: Box::new(View(w.clone())),
            interceptor: Box::new(Tap(w.clone())),
            writer: Box::new(Writer(w.clone())),
        };
        let h = Hooks {
            completer: Arc::new(Engine(w.clone())),
            recording: Box::new(|| false),
            permitted: Box::new(move || permitted),
            own_pid: 1,
        };
        start(p, h, cfg)
    }

    fn wait_for(w: &W, what: &str, f: impl Fn(&World) -> bool) {
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs(3) {
            if f(&w.lock().unwrap()) {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("timed out waiting for {what}");
    }

    fn sink(w: &W) -> KeySink {
        wait_for(w, "tap", |w| w.sink.is_some());
        w.lock().unwrap().sink.clone().unwrap()
    }

    fn letter(c: char) -> KeyEvent {
        KeyEvent {
            text: Some(c),
            ..KeyEvent::new(Key::Letter)
        }
    }

    #[test]
    fn type_pause_show_accept() {
        let w = world("今天天气", Some("很好"));
        let a = launch(&w, true);
        let s = sink(&w);
        assert_eq!(a.status(), Status::Running);
        a.set_diagnostics(true);
        assert!(!s.key_down(&letter('x')));
        wait_for(&w, "ghost", |w| w.shows == vec!["很好".to_string()]);
        let tab = KeyEvent::new(Key::Tab);
        assert!(s.key_down(&tab), "Tab should be swallowed while shown");
        assert!(s.key_up(tab.code));
        wait_for(&w, "accepted", |w| w.accepted == vec!["很好".to_string()]);
        assert_eq!(w.lock().unwrap().before, "今天天气很好");
        assert_eq!(w.lock().unwrap().methods, vec![InsertMethod::Keys]);
        // 灰字收起后 Tab 原样放行
        assert!(!s.key_down(&tab));
        assert!(!s.key_up(tab.code));
        let d = a.diagnostics().unwrap();
        assert_eq!(d.insert.unwrap().verify, Verify::Ok);
        a.stop();
        // 预热发不发取决于线程调度（按键后 40 毫秒 vs 停顿 60 毫秒），这里不断言；控制器的单测里按确定的时间测
        assert_eq!(w.lock().unwrap().tap_stops, 1);
    }

    #[test]
    fn chinese_ime_pastes() {
        let w = world("你好", Some("世界"));
        w.lock().unwrap().cjk = true;
        let a = launch(&w, true);
        let s = sink(&w);
        // 中文输入法下空格是上屏键：不算组字
        assert!(!s.key_down(&KeyEvent::new(Key::Space)));
        wait_for(&w, "ghost", |w| !w.shows.is_empty());
        assert!(s.key_down(&KeyEvent::new(Key::Tab)));
        wait_for(&w, "accepted", |w| !w.accepted.is_empty());
        assert_eq!(w.lock().unwrap().methods, vec![InsertMethod::Paste]);
        drop(a);
    }

    #[test]
    fn chinese_ime_uses_keys_when_the_platform_says_so() {
        // Windows：微软拼音不吞合成的 Unicode 按键（工作包 3 实测），不借剪贴板
        let w = world("你好", Some("世界"));
        w.lock().unwrap().cjk = true;
        let a = launch_with(
            &w,
            true,
            Config {
                pause_ms: 60,
                paste_when_cjk: false,
                ..Config::default()
            },
        );
        let s = sink(&w);
        assert!(!s.key_down(&KeyEvent::new(Key::Space)));
        wait_for(&w, "ghost", |w| !w.shows.is_empty());
        assert!(s.key_down(&KeyEvent::new(Key::Tab)));
        wait_for(&w, "accepted", |w| !w.accepted.is_empty());
        assert_eq!(w.lock().unwrap().methods, vec![InsertMethod::Keys]);
        drop(a);
    }

    #[test]
    fn partial_insert_is_rolled_back_and_not_recorded() {
        let w = world("abc", Some("defg"));
        w.lock().unwrap().swallow_after = Some(2);
        let a = launch(&w, true);
        a.set_diagnostics(true);
        let s = sink(&w);
        s.key_down(&letter('c'));
        wait_for(&w, "ghost", |w| !w.shows.is_empty());
        assert!(s.key_down(&KeyEvent::new(Key::Tab)));
        let t = Instant::now();
        while a.diagnostics().and_then(|d| d.insert).is_none() {
            assert!(t.elapsed() < Duration::from_secs(3));
            std::thread::sleep(Duration::from_millis(5));
        }
        let r = a.diagnostics().unwrap().insert.unwrap();
        assert_eq!(r.verify, Verify::Partial(2));
        assert!(r.rolled_back);
        let w2 = w.lock().unwrap();
        assert_eq!(w2.before, "abc");
        assert!(w2.accepted.is_empty());
        drop(w2);
        a.stop();
    }

    #[test]
    fn escape_passes_and_hides() {
        let w = world("hello", Some(" world"));
        let a = launch(&w, true);
        let s = sink(&w);
        s.key_down(&letter('o'));
        wait_for(&w, "ghost", |w| !w.shows.is_empty());
        assert!(!s.key_down(&KeyEvent::new(Key::Escape)));
        wait_for(&w, "hide", |w| w.hides >= 1);
        assert!(!s.key_down(&KeyEvent::new(Key::Tab)));
        a.stop();
        assert!(w.lock().unwrap().accepted.is_empty());
    }

    #[test]
    fn no_permission_means_no_tap() {
        let w = world("x", Some("y"));
        let a = launch(&w, false);
        let t = Instant::now();
        while a.status() != Status::NoPermission {
            assert!(t.elapsed() < Duration::from_secs(3));
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(w.lock().unwrap().tap_starts, 0);
        a.stop();
    }

    #[test]
    fn tap_failure_is_reported() {
        let w = world("x", Some("y"));
        w.lock().unwrap().tap_fails = true;
        let a = launch(&w, true);
        let t = Instant::now();
        while !matches!(a.status(), Status::TapFailed(_)) {
            assert!(t.elapsed() < Duration::from_secs(3));
            std::thread::sleep(Duration::from_millis(5));
        }
        a.stop();
    }

    #[test]
    fn blocked_apps_are_never_read() {
        let w = world("secret", Some("more"));
        w.lock().unwrap().app_id = "com.googlecode.iterm2".into();
        let a = launch(&w, true);
        let s = sink(&w);
        for c in "abc".chars() {
            s.key_down(&letter(c));
        }
        std::thread::sleep(Duration::from_millis(200));
        let w2 = w.lock().unwrap();
        assert_eq!(w2.reads, 0);
        assert!(w2.shows.is_empty());
        drop(w2);
        a.stop();
    }

    #[test]
    fn stopping_disarms_and_removes_the_tap() {
        let w = world("hi", Some(" there"));
        let a = launch(&w, true);
        let s = sink(&w);
        s.key_down(&letter('i'));
        wait_for(&w, "ghost", |w| !w.shows.is_empty());
        a.stop();
        // 拦截线程手里如果还留着 sink：什么都不吞
        assert!(!s.key_down(&KeyEvent::new(Key::Tab)));
        let w = w.lock().unwrap();
        assert_eq!(w.tap_stops, 1);
        assert!(w.hides >= 1);
    }

    #[test]
    fn a_crash_cleans_up() {
        let w = world("hi", Some(" there"));
        w.lock().unwrap().panic_on_read = true;
        let a = launch(&w, true);
        let s = sink(&w);
        s.key_down(&letter('i'));
        let t = Instant::now();
        while a.status() != Status::Crashed {
            assert!(t.elapsed() < Duration::from_secs(3));
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(!s.key_down(&KeyEvent::new(Key::Tab)));
        assert_eq!(w.lock().unwrap().tap_stops, 1);
        drop(a);
    }

    #[test]
    fn synthetic_keys_are_ignored() {
        let w = world("hi", Some(" there"));
        let a = launch(&w, true);
        let s = sink(&w);
        let ev = KeyEvent {
            synthetic: true,
            ..letter('x')
        };
        assert!(!s.key_down(&ev));
        std::thread::sleep(Duration::from_millis(150));
        assert!(w.lock().unwrap().shows.is_empty());
        a.stop();
    }
}
