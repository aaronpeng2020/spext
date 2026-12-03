//! SPEXT 联想补全 macOS 原型（阶段 0）。不是产品代码，只用来验证三件事：
//! 读光标前文字和光标位置、画灰字、只在有灰字时拦截 Tab 并把联想写进输入框。
//!
//! 子命令：
//!   check                       看权限和系统状态，不需要任何权限
//!   overlay-demo [--seconds 3]  在屏幕上显示几秒灰字窗口，自检「不抢焦点、鼠标穿透」，存一张 PNG；不需要权限
//!   probe [--seconds 20]        每秒读一次当前焦点输入框，打印角色、光标前文字、光标位置等；需要「辅助功能」权限
//!   run [--seconds 60] ...      完整流程；需要「辅助功能」和「输入监控」权限。到时间自动退出
//!
//! 详见 README.md。

#![allow(unused_unsafe)] // objc2-app-kit 有的方法在不同版本里一会儿 unsafe 一会儿 safe，统一包在 unsafe 里

mod ax;
mod ffi;
mod logic;
mod overlay;
mod system;
mod tap;

use logic::{classify_element, clean_suggestion, CompositionTracker, Rect, Skip};
use objc2::MainThreadMarker;
use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy, NSWorkspace};
use std::cell::RefCell;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};
use tap::{Ev, INPUT_SEQ, SUGGESTION_VISIBLE};

// ---------------- 参数 ----------------

#[derive(Clone, Debug)]
struct Opts {
    seconds: u64,
    debounce_ms: u64,
    fixed: Option<String>,
    server: Option<String>,
    personal: Option<String>,
    insert: String,
    max_units: usize,
    n_predict: u32,
    enable_web_ax: bool,
    snapshot: Option<String>,
    text: String,
}

fn parse_opts(args: &[String]) -> Opts {
    let mut o = Opts {
        seconds: 60,
        debounce_ms: 150,
        fixed: None,
        server: None,
        personal: None,
        insert: "unicode".into(),
        max_units: 12,
        n_predict: 20,
        enable_web_ax: false,
        snapshot: None,
        text: "这是灰字联想 gray suggestion".into(),
    };
    let mut i = 0;
    while i < args.len() {
        let v = args.get(i + 1).cloned().unwrap_or_default();
        match args[i].as_str() {
            "--seconds" => o.seconds = v.parse().unwrap_or(60),
            "--debounce-ms" => o.debounce_ms = v.parse().unwrap_or(150),
            "--fixed" => o.fixed = Some(v),
            "--server" => o.server = Some(v),
            "--personal" => o.personal = Some(v),
            "--insert" => o.insert = v,
            "--max-units" => o.max_units = v.parse().unwrap_or(12),
            "--n-predict" => o.n_predict = v.parse().unwrap_or(20),
            "--snapshot" => o.snapshot = Some(v),
            "--text" => o.text = v,
            "--enable-web-ax" => {
                o.enable_web_ax = true;
                i += 1;
                continue;
            }
            other => {
                eprintln!("不认识的参数：{other}");
                std::process::exit(2);
            }
        }
        i += 2;
    }
    // 拦截键盘的进程最多跑 10 分钟
    o.seconds = o.seconds.clamp(1, 600);
    o
}

/// 硬性自动退出：不管主线程在干什么，到时间直接结束进程（拦截随进程一起消失）。
fn arm_watchdog(seconds: u64) {
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(seconds));
        eprintln!("[watchdog] {seconds} 秒到，自动退出");
        std::process::exit(0);
    });
}

// ---------------- check ----------------

fn cmd_check() {
    let (src_type, src_id) = system::current_input_source();
    println!("辅助功能（AXIsProcessTrusted）：{}", ax::is_trusted());
    println!("输入监控（CGPreflightListenEventAccess）：{}", unsafe { ffi::CGPreflightListenEventAccess() });
    println!("发送按键（CGPreflightPostEventAccess）：{}", unsafe { ffi::CGPreflightPostEventAccess() });
    println!("安全输入（IsSecureEventInputEnabled）：{}", system::secure_input_enabled());
    println!(
        "当前输入源：{src_id}（{src_type}）→ 中日韩输入法：{}",
        logic::is_cjk_input_source(&src_type, &src_id)
    );
    println!("主屏高度：{}", system::main_display_height());
    if !ax::is_trusted() {
        println!("\n没有辅助功能权限。授权方法见 README「授权」：系统设置 → 隐私与安全性 → 辅助功能 / 输入监控，");
        println!("把运行本程序的终端应用（或本程序本身）加进去并打开开关，然后重新打开终端。");
    }
}

// ---------------- overlay-demo ----------------

fn frontmost() -> String {
    let ws = NSWorkspace::sharedWorkspace();
    match ws.frontmostApplication() {
        Some(app) => format!(
            "{} (pid {})",
            app.localizedName().map(|s| s.to_string()).unwrap_or_default(),
            app.processIdentifier()
        ),
        None => "无".into(),
    }
}

thread_local! {
    static OVERLAY: RefCell<Option<overlay::Overlay>> = const { RefCell::new(None) };
    static UI_RX: RefCell<Option<Receiver<Ui>>> = const { RefCell::new(None) };
    static WORKER_TX: RefCell<Option<Sender<Ev>>> = const { RefCell::new(None) };
    static TICKS: RefCell<u64> = const { RefCell::new(0) };
    static DEMO: RefCell<Option<DemoState>> = const { RefCell::new(None) };
}

struct DemoState {
    front_before: String,
    snapshot: Option<String>,
    seconds: u64,
    started: Instant,
    reported: bool,
}

#[derive(Debug)]
enum Ui {
    Show { caret: Rect, text: String },
    Hide,
}

fn add_main_timer(interval: f64) {
    use core_foundation::date::CFAbsoluteTimeGetCurrent;
    use core_foundation::runloop::{kCFRunLoopCommonModes, CFRunLoop, CFRunLoopTimer};
    let timer = CFRunLoopTimer::new(
        unsafe { CFAbsoluteTimeGetCurrent() } + interval,
        interval,
        0,
        0,
        main_tick,
        std::ptr::null_mut(),
    );
    CFRunLoop::get_main().add_timer(&timer, unsafe { kCFRunLoopCommonModes });
}

/// 主线程定时器（约 60 次 / 秒）：执行工作线程发来的显示 / 隐藏命令，定期报告输入源。
extern "C" fn main_tick(_t: core_foundation::runloop::CFRunLoopTimerRef, _info: *mut std::ffi::c_void) {
    let primary_h = system::main_display_height();
    UI_RX.with(|rx| {
        if let Some(rx) = rx.borrow().as_ref() {
            while let Ok(msg) = rx.try_recv() {
                OVERLAY.with(|o| {
                    if let Some(o) = o.borrow().as_ref() {
                        match msg {
                            Ui::Show { caret, text } => o.show(&caret, &text, primary_h),
                            Ui::Hide => o.hide(),
                        }
                    }
                });
            }
        }
    });
    let n = TICKS.with(|t| {
        *t.borrow_mut() += 1;
        *t.borrow()
    });
    // 每 ~200 毫秒读一次输入源（TIS 要在主线程调用）
    if n % 12 == 0 {
        WORKER_TX.with(|tx| {
            if let Some(tx) = tx.borrow().as_ref() {
                let (t, id) = system::current_input_source();
                let _ = tx.send(Ev::InputSource { cjk: logic::is_cjk_input_source(&t, &id) });
            }
        });
    }
    DEMO.with(|d| {
        let mut d = d.borrow_mut();
        if let Some(st) = d.as_mut() {
            if !st.reported && st.started.elapsed() > Duration::from_millis(600) {
                st.reported = true;
                demo_report(st);
            }
            if st.started.elapsed() > Duration::from_secs(st.seconds) {
                OVERLAY.with(|o| o.borrow().as_ref().map(|o| o.hide()));
                println!("演示结束，退出");
                std::process::exit(0);
            }
        }
    });
}

fn demo_report(st: &DemoState) {
    let pid = std::process::id() as i64;
    let me = unsafe { NSApplication::sharedApplication(MainThreadMarker::new().unwrap()) };
    OVERLAY.with(|o| {
        let o = o.borrow();
        let o = o.as_ref().unwrap();
        println!("灰字窗口可见：{}", o.is_visible());
        println!("灰字窗口是 key window（会抢键盘焦点）：{}", o.is_key());
        println!("本进程是前台应用：{}", me.isActive());
        println!("鼠标穿透（ignoresMouseEvents）：{}", o.ignores_mouse());
        let f = o.frame();
        println!("窗口 frame（AppKit 坐标）：x={} y={} w={} h={}", f.origin.x, f.origin.y, f.size.width, f.size.height);
        let wins: Vec<_> = system::on_screen_windows().into_iter().filter(|w| w.pid == pid).collect();
        for w in &wins {
            println!(
                "CGWindowList 里的本进程窗口：layer={} alpha={} bounds=({}, {}, {}×{})",
                w.layer, w.alpha, w.bounds.x, w.bounds.y, w.bounds.w, w.bounds.h
            );
        }
        if wins.is_empty() {
            println!("CGWindowList 里没有本进程的窗口（窗口没上屏）");
        }
        if let Some(p) = &st.snapshot {
            match o.snapshot_png(p) {
                Ok(()) => println!("灰字截图已存：{p}"),
                Err(e) => println!("截图失败：{e}"),
            }
        }
    });
    let after = frontmost();
    println!("前台应用：显示前 {} → 显示后 {}", st.front_before, after);
    println!("焦点没有被抢走：{}", st.front_before == after);
}

fn cmd_overlay_demo(o: Opts) {
    let mtm = MainThreadMarker::new().expect("要在主线程运行");
    let app = NSApplication::sharedApplication(mtm);
    // Accessory：没有 Dock 图标、没有菜单栏，不会因为启动而变成前台应用
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    let front_before = frontmost();
    let ov = overlay::Overlay::new(mtm);
    // 放在主屏左上角附近（Ax 坐标），一个 18 像素高的「光标」
    ov.show(&Rect { x: 240.0, y: 160.0, w: 0.0, h: 18.0 }, &o.text, system::main_display_height());
    OVERLAY.with(|c| *c.borrow_mut() = Some(ov));
    DEMO.with(|d| {
        *d.borrow_mut() = Some(DemoState {
            front_before,
            snapshot: o.snapshot.clone(),
            seconds: o.seconds.min(30),
            started: Instant::now(),
            reported: false,
        })
    });
    arm_watchdog(o.seconds.min(30) + 5);
    add_main_timer(1.0 / 60.0);
    app.run();
}

// ---------------- probe ----------------

fn cmd_probe(o: Opts) {
    if !ax::is_trusted() {
        cmd_check();
        std::process::exit(1);
    }
    arm_watchdog(o.seconds + 2);
    let mut enabled_pids = std::collections::HashSet::new();
    for _ in 0..o.seconds {
        let (t, id) = system::current_input_source();
        let ime: Vec<String> = system::ime_candidate_windows()
            .iter()
            .map(|w| format!("{}@({:.0},{:.0} {:.0}×{:.0})", w.owner, w.bounds.x, w.bounds.y, w.bounds.w, w.bounds.h))
            .collect();
        match ax::read_focused(400) {
            Ok(c) => {
                if o.enable_web_ax && enabled_pids.insert(c.pid) {
                    let (a, b) = ax::enable_web_accessibility(c.pid);
                    println!("  已对 pid {} 设置 AXManualAccessibility（{a}）/ AXEnhancedUserInterface（{b:?}）", c.pid);
                }
                let tail: String = c.before.chars().rev().take(30).collect::<Vec<_>>().into_iter().rev().collect();
                println!(
                    "[{}] {}/{} protected={} 选区={:?} 光标后还有 {} 字 光标={:?} marked={:?} 读取 {:.1}ms | 光标前：{:?}",
                    c.app, c.role, c.subrole, c.protected, (c.selection.location, c.selection.length), c.chars_after,
                    c.caret.map(|(r, s)| (format!("{:.0},{:.0} h{:.0}", r.x, r.y, r.h), s)),
                    c.marked.map(|m| (m.location, m.length)), c.read_ms, tail
                );
            }
            Err(e) => println!("读取失败：{e}"),
        }
        println!(
            "  安全输入={} 输入源={id}（中日韩={}） 输入法候选窗={:?}",
            system::secure_input_enabled(),
            logic::is_cjk_input_source(&t, &id),
            ime
        );
        std::thread::sleep(Duration::from_secs(1));
    }
}

// ---------------- run ----------------

fn personal_header(path: &str) -> String {
    let v: serde_json::Value = match std::fs::read_to_string(path).ok().and_then(|s| serde_json::from_str(&s).ok()) {
        Some(v) => v,
        None => return String::new(),
    };
    let list = |k: &str| -> Vec<String> {
        v[k].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default()
    };
    let mut s = format!("我常用的词：{}\n我最近写过的话：\n", list("vocabulary").join("、"));
    for h in list("history") {
        s += &h;
        s += "\n";
    }
    s + "\n"
}

fn complete(server: &str, prompt: &str, n_predict: u32) -> Result<(String, f64), String> {
    let t = Instant::now();
    let body = serde_json::json!({
        "prompt": prompt, "n_predict": n_predict, "temperature": 0, "top_k": 1,
        "stop": ["\n"], "cache_prompt": true
    });
    let resp: serde_json::Value = ureq::post(&format!("{server}/completion"))
        .timeout(Duration::from_secs(3))
        .send_json(body)
        .map_err(|e| e.to_string())?
        .into_json()
        .map_err(|e| e.to_string())?;
    Ok((resp["content"].as_str().unwrap_or("").to_string(), t.elapsed().as_secs_f64() * 1000.0))
}

struct Worker {
    o: Opts,
    header: String,
    ui: Sender<Ui>,
    tracker: CompositionTracker,
    ime_cjk: bool,
    suggestion: Option<String>,
    last_key: Instant,
    deadline: Option<Instant>,
    web_ax_done: std::collections::HashSet<i32>,
}

impl Worker {
    fn hide(&mut self) {
        if self.suggestion.take().is_some() {
            SUGGESTION_VISIBLE.store(false, Ordering::SeqCst);
            let _ = self.ui.send(Ui::Hide);
        }
    }

    fn run(mut self, rx: Receiver<Ev>) {
        loop {
            let wait = match self.deadline {
                Some(d) => d.saturating_duration_since(Instant::now()),
                None => Duration::from_secs(1),
            };
            match rx.recv_timeout(wait) {
                Ok(Ev::Key { code, modifiers }) => {
                    self.tracker.on_key(code, self.ime_cjk, modifiers);
                    self.hide();
                    self.last_key = Instant::now();
                    // Esc：用户不要联想；带 ⌘⌃⌥ 的快捷键：不是在打字
                    self.deadline = if code == logic::keycode::ESCAPE || modifiers {
                        None
                    } else {
                        Some(self.last_key + Duration::from_millis(self.o.debounce_ms))
                    };
                }
                Ok(Ev::Mouse) => {
                    self.hide();
                    self.tracker.reset();
                    self.deadline = None;
                }
                Ok(Ev::Accept) => {
                    if let Some(s) = self.suggestion.take() {
                        let _ = self.ui.send(Ui::Hide);
                        let t = Instant::now();
                        let res = match self.o.insert.as_str() {
                            "ax" => ax::insert_via_ax(&s),
                            "paste" => {
                                system::insert_via_paste(&s);
                                Ok(())
                            }
                            _ => {
                                system::insert_via_unicode_events(&s);
                                Ok(())
                            }
                        };
                        println!("[accept] 写入 {:?}，方式 {}，{:?}，用时 {:.0}ms", s, self.o.insert, res, t.elapsed().as_secs_f64() * 1000.0);
                        // 接受后再停顿一下，接着出下一段联想
                        self.last_key = Instant::now();
                        self.deadline = Some(self.last_key + Duration::from_millis(self.o.debounce_ms + 100));
                    }
                }
                Ok(Ev::InputSource { cjk }) => self.ime_cjk = cjk,
                Err(RecvTimeoutError::Timeout) => {
                    if let Some(d) = self.deadline {
                        if Instant::now() >= d {
                            self.deadline = None;
                            if let Err(skip) = self.trigger() {
                                println!("[skip] {skip}");
                            }
                        }
                    }
                }
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    }

    /// 停顿到了：读上下文 → 判断要不要出联想 → 请求联想 → 显示。
    fn trigger(&mut self) -> Result<(), String> {
        let seq0 = INPUT_SEQ.load(Ordering::SeqCst);
        if system::secure_input_enabled() {
            return Err(format!("{:?}", Skip::SecureInput));
        }
        if self.tracker.composing() {
            return Err(format!("{:?}（输入法正在组字）", Skip::Composing));
        }
        let ctx = ax::read_focused(400)?;
        if self.o.enable_web_ax && self.web_ax_done.insert(ctx.pid) {
            ax::enable_web_accessibility(ctx.pid);
        }
        if ctx.protected {
            return Err(format!("{:?}（AXProtectedContent）", Skip::PasswordField));
        }
        classify_element(&ctx.role, &ctx.subrole).map_err(|s| format!("{s:?}（{} {}/{}）", ctx.app, ctx.role, ctx.subrole))?;
        if ctx.selection.length > 0 {
            return Err(format!("{:?}", Skip::HasSelection));
        }
        if let Some(m) = ctx.marked {
            if m.length > 0 {
                return Err(format!("{:?}（AXTextInputMarkedRange 长度 {}）", Skip::Composing, m.length));
            }
        }
        if ctx.chars_after > 0 && !ctx.before.is_empty() {
            // 原型只在行尾 / 文末出联想；光标在一行中间时灰字会盖住后面的字
            return Err(format!("{:?}（光标后还有 {} 字）", Skip::CaretNotAtEnd, ctx.chars_after));
        }
        let (caret, src) = ctx.caret.ok_or("拿不到光标位置")?;
        if ctx.before.trim().is_empty() {
            return Err("光标前没有文字".into());
        }
        let (raw, model_ms) = match (&self.o.fixed, &self.o.server) {
            (Some(f), _) => (f.clone(), 0.0),
            (None, Some(server)) => complete(server, &format!("{}{}", self.header, ctx.before), self.o.n_predict)?,
            (None, None) => ("一下，谢谢".to_string(), 0.0),
        };
        let since_key = self.last_key.elapsed().as_secs_f64() * 1000.0;
        // 读上下文和请求模型期间用户又打字或点了鼠标：结果作废（新的停顿会重新触发）
        if INPUT_SEQ.load(Ordering::SeqCst) != seq0 {
            return Err("结果过期（用户又打字了）".into());
        }
        let text = clean_suggestion(&ctx.before, &raw, self.o.max_units).ok_or("联想为空")?;
        println!(
            "[show] {} {}/{} 光标来源 {:?} 读上下文 {:.1}ms 模型 {:.0}ms 停顿到显示 {:.0}ms：{:?} ⇒ {:?}",
            ctx.app, ctx.role, ctx.subrole, src, ctx.read_ms, model_ms, since_key,
            ctx.before.chars().rev().take(20).collect::<String>().chars().rev().collect::<String>(),
            text
        );
        self.suggestion = Some(text.clone());
        SUGGESTION_VISIBLE.store(true, Ordering::SeqCst);
        let _ = self.ui.send(Ui::Show { caret, text });
        Ok(())
    }
}

fn cmd_run(o: Opts) {
    if !ax::is_trusted() {
        cmd_check();
        std::process::exit(1);
    }
    arm_watchdog(o.seconds);
    println!("运行 {} 秒后自动退出。停顿 {}ms 出联想，Tab 接受，Esc 取消。", o.seconds, o.debounce_ms);
    let mtm = MainThreadMarker::new().expect("要在主线程运行");
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    let (ev_tx, ev_rx) = channel::<Ev>();
    let (ui_tx, ui_rx) = channel::<Ui>();
    if let Err(e) = tap::spawn(ev_tx.clone()) {
        eprintln!("{e}");
        std::process::exit(1);
    }
    let header = o.personal.as_deref().map(personal_header).unwrap_or_default();
    let worker = Worker {
        o: o.clone(),
        header,
        ui: ui_tx,
        tracker: CompositionTracker::default(),
        ime_cjk: false,
        suggestion: None,
        last_key: Instant::now(),
        deadline: None,
        web_ax_done: Default::default(),
    };
    std::thread::Builder::new().name("worker".into()).spawn(move || worker.run(ev_rx)).unwrap();
    OVERLAY.with(|c| *c.borrow_mut() = Some(overlay::Overlay::new(mtm)));
    UI_RX.with(|c| *c.borrow_mut() = Some(ui_rx));
    WORKER_TX.with(|c| *c.borrow_mut() = Some(ev_tx));
    add_main_timer(1.0 / 60.0);
    app.run();
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let cmd = args.get(1).map(|s| s.as_str()).unwrap_or("check");
    let o = parse_opts(&args[2.min(args.len())..]);
    match cmd {
        "check" => cmd_check(),
        "overlay-demo" => cmd_overlay_demo(o),
        "probe" => cmd_probe(o),
        "run" => cmd_run(o),
        _ => {
            eprintln!("用法：autocomplete-proto [check | overlay-demo | probe | run] [选项]，见 README.md");
            std::process::exit(2);
        }
    }
}
