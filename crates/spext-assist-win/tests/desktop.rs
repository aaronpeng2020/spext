//! 在真实桌面上跑完整流程（Windows；默认忽略，CI 里显式跑：`cargo test -- --ignored --test-threads=1`）。
//!
//! 记事本里打字 → runner 用真的四个 Windows 实现和一个固定回答的假引擎 → 灰字出现（可见、不抢焦点、在光标附近）
//! → 合成 Tab → 联想写进去、没有制表符；灰字没显示时 Tab 原样到达记事本；按词接受（Alt+→）不激活菜单；
//! 钩子被「静默摘掉」后自己发现并重装。
//!
//! 每个测试自己启动记事本，结束时按进程号结束它（`Launched` 的 drop）。

#![cfg(windows)]

use spext_assist_win::testkit::{self, Launched};
use spext_assist_win::{HookStats, WinGhost, WinHook, WinReader, WinWriter};
use spext_core::autocomplete::assist::control::{Config, Diagnostics};
use spext_core::autocomplete::assist::runner::{self, Assist, Hooks, Platform, Status};
use spext_core::autocomplete::assist::{Completer, Offer, Proposal, Request};
use spext_core::autocomplete::HideReason;
use std::process::Command;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::Instant;

const VK_TAB: u16 = 0x09;
const VK_RIGHT: u16 = 0x27;
const VK_MENU: u16 = 0x12;
const VK_END: u16 = 0x23;

/// 固定回答的假引擎：光标前以 `prefix` 结尾时给 `offer`，否则「没把握」。
struct Fixed {
    rules: Vec<(String, String, Vec<String>)>,
    accepted: Arc<Mutex<Vec<String>>>,
    asked: Arc<Mutex<Vec<String>>>,
}

impl Completer for Fixed {
    fn prewarm(&self, _req: &Request) {}

    fn suggest(&self, req: &Request) -> Proposal {
        if let Ok(mut a) = self.asked.lock() {
            a.push(req.before.clone());
        }
        let hit = self
            .rules
            .iter()
            .find(|(p, _, _)| req.before.ends_with(p.as_str()));
        Proposal {
            result: match hit {
                Some((_, text, words)) => Ok(Offer {
                    text: text.clone(),
                    words: words.clone(),
                    confidence: 0.9,
                }),
                None => Err(HideReason::LowConfidence),
            },
            total_ms: 1.0,
            first_piece_ms: Some(1.0),
        }
    }

    fn cancel(&self) {}

    fn accepted(&self, _req: &Request, text: &str) {
        if let Ok(mut a) = self.accepted.lock() {
            a.push(text.to_string());
        }
    }
}

struct Rig {
    // 先停联想（drop 时拆钩子），再结束记事本
    assist: Option<Assist>,
    _notepad: Launched,
    edit: isize,
    main: isize,
    ghost: isize,
    stats: Arc<HookStats>,
    accepted: Arc<Mutex<Vec<String>>>,
    asked: Arc<Mutex<Vec<String>>>,
}

impl Drop for Rig {
    fn drop(&mut self) {
        if let Some(a) = self.assist.take() {
            a.stop();
        }
        testkit::release_modifiers();
    }
}

impl Rig {
    fn start(rules: &[(&str, &str, &[&str])]) -> Rig {
        spext_assist_win::per_monitor_dpi_process();
        testkit::release_modifiers();
        let notepad = Launched::spawn(&mut Command::new("notepad.exe")).expect("launch notepad");
        let mut main = 0;
        assert!(
            testkit::wait_until(15_000, || {
                main = testkit::windows_of(notepad.pid)
                    .first()
                    .copied()
                    .unwrap_or(0);
                main != 0
            }),
            "notepad window did not appear"
        );
        let edit = ["Edit", "RichEditD2DPT"]
            .iter()
            .find_map(|c| testkit::child_of_class(main, c))
            .expect("notepad edit control");
        assert!(
            testkit::bring_to_front(main),
            "could not bring notepad to the foreground"
        );

        let accepted = Arc::new(Mutex::new(Vec::new()));
        let asked = Arc::new(Mutex::new(Vec::new()));
        let completer = Fixed {
            rules: rules
                .iter()
                .map(|(p, t, w)| {
                    (
                        p.to_string(),
                        t.to_string(),
                        w.iter().map(|s| s.to_string()).collect(),
                    )
                })
                .collect(),
            accepted: accepted.clone(),
            asked: asked.clone(),
        };
        let ghost = WinGhost::new();
        let ghost_hwnd = ghost.hwnd();
        assert_ne!(ghost_hwnd, 0, "ghost window was not created");
        let hook = WinHook::new();
        let stats = hook.stats();
        let platform = Platform {
            reader: Box::new(WinReader::new()),
            ghost: Box::new(ghost),
            interceptor: Box::new(hook),
            writer: Box::new(WinWriter::new()),
        };
        let hooks = Hooks {
            completer: Arc::new(completer),
            recording: Box::new(|| false),
            permitted: Box::new(|| true),
            own_pid: std::process::id() as i64,
        };
        let assist = runner::start(platform, hooks, Config::default());
        assist.set_diagnostics(true);
        assert!(
            testkit::wait_until(5_000, || assist.status() == Status::Running),
            "assist did not start: {:?}",
            assist.status()
        );
        Rig {
            assist: Some(assist),
            _notepad: notepad,
            edit,
            main,
            ghost: ghost_hwnd,
            stats,
            accepted,
            asked,
        }
    }

    fn text(&self) -> String {
        testkit::window_text(self.edit)
    }

    fn diag(&self) -> Option<Diagnostics> {
        self.assist.as_ref()?.diagnostics()
    }

    fn wait_text(&self, want: &str, ms: u64) -> bool {
        testkit::wait_until(ms, || self.text() == want)
    }

    fn wait_ghost(&self, visible: bool, ms: u64) -> bool {
        testkit::wait_until(ms, || testkit::visible(self.ghost) == visible)
    }

    fn explain(&self) -> String {
        format!(
            "text={:?} ghost_visible={} fg={} notepad={} diag={:?} asked={:?} stats={:?}",
            self.text(),
            testkit::visible(self.ghost),
            testkit::foreground_window(),
            self.main,
            self.diag(),
            self.asked.lock().map(|a| a.clone()).unwrap_or_default(),
            self.stats
        )
    }
}

#[test]
#[ignore = "needs a Windows desktop session (CI runs it explicitly)"]
fn tab_accepts_only_while_a_ghost_is_shown() {
    let rig = Rig::start(&[("Hello wor", "ld from SPEXT", &["ld", " from", " SPEXT"])]);
    let t0 = Instant::now();
    testkit::type_ascii("Hello wor", 30);
    assert!(
        rig.wait_text("Hello wor", 3_000),
        "typing failed: {}",
        rig.explain()
    );

    // 灰字出现：可见、记事本还在前台、位置在光标附近
    assert!(
        rig.wait_ghost(true, 5_000),
        "ghost did not show: {}",
        rig.explain()
    );
    let shown_ms = t0.elapsed().as_millis();
    assert_eq!(
        testkit::foreground_window(),
        rig.main,
        "ghost stole the foreground"
    );
    let d = rig.diag().expect("diagnostics");
    assert_eq!(d.outcome, "shown", "{}", rig.explain());
    let caret = d.caret.expect("caret");
    let placed = WinGhost::last_placed().expect("placed");
    println!(
        "shown after {shown_ms} ms; caret {:?} ({:?}); ghost at {:?}; read {:?} ms; role {}",
        caret, d.caret_source, placed, d.read_ms, d.role
    );
    assert!(
        (f64::from(placed.x) - caret.0).abs() < 40.0,
        "ghost x {} too far from caret x {}",
        placed.x,
        caret.0
    );
    let mid = caret.1 + caret.2 / 2.0;
    assert!(
        f64::from(placed.y) <= mid && mid <= f64::from(placed.y + placed.h),
        "ghost {:?} does not straddle the caret line {mid}",
        placed
    );

    // Tab：被吞掉，联想写进去，没有制表符
    let swallowed_before = rig.stats.swallowed.load(Ordering::SeqCst);
    testkit::tap(VK_TAB);
    assert!(
        rig.wait_text("Hello world from SPEXT", 3_000),
        "accept failed: {}",
        rig.explain()
    );
    assert!(
        rig.wait_ghost(false, 2_000),
        "ghost still visible after accepting"
    );
    assert_eq!(
        rig.stats.swallowed.load(Ordering::SeqCst) - swallowed_before,
        2,
        "should swallow exactly the Tab down and its key up"
    );
    assert!(testkit::wait_until(2_000, || rig
        .accepted
        .lock()
        .is_ok_and(|a| a.contains(&"ld from SPEXT".to_string()))));
    // 写完控制器会马上重读一次，诊断里的写入记录可能已经被新的一轮盖掉；文字对上就是写对了
    println!(
        "insert under zh IME: {:?}; input source {:?}",
        rig.diag().and_then(|d| d.insert),
        rig.diag().map(|d| (d.input_source, d.ime_cjk))
    );

    // 没有灰字时 Tab 原样到达记事本
    std::thread::sleep(std::time::Duration::from_millis(800));
    assert!(
        !testkit::visible(rig.ghost),
        "unexpected ghost: {}",
        rig.explain()
    );
    let swallowed_before = rig.stats.swallowed.load(Ordering::SeqCst);
    testkit::tap(VK_TAB);
    assert!(
        rig.wait_text("Hello world from SPEXT\t", 3_000),
        "Tab did not reach notepad: {}",
        rig.explain()
    );
    assert_eq!(rig.stats.swallowed.load(Ordering::SeqCst), swallowed_before);
    drop(rig);
}

#[test]
#[ignore = "needs a Windows desktop session (CI runs it explicitly)"]
fn other_keys_pass_and_dismiss_the_ghost() {
    let rig = Rig::start(&[("Good morn", "ing everyone", &["ing", " everyone"])]);
    testkit::type_ascii("Good morn", 30);
    assert!(
        rig.wait_ghost(true, 5_000),
        "ghost did not show: {}",
        rig.explain()
    );
    // 继续打别的字：灰字收起，字照常进去，什么都没吞
    let swallowed = rig.stats.swallowed.load(Ordering::SeqCst);
    testkit::type_ascii("x", 0);
    assert!(rig.wait_text("Good mornx", 2_000), "{}", rig.explain());
    assert!(
        rig.wait_ghost(false, 2_000),
        "ghost still visible: {}",
        rig.explain()
    );
    // Esc、方向键原样到达（End 在行尾不改文字）
    testkit::tap(VK_END);
    assert_eq!(rig.stats.swallowed.load(Ordering::SeqCst), swallowed);
    assert_eq!(rig.text(), "Good mornx");
}

#[test]
#[ignore = "needs a Windows desktop session (CI runs it explicitly)"]
fn alt_right_accepts_one_word_without_opening_the_menu() {
    let rig = Rig::start(&[("Good morn", "ing everyone", &["ing", " everyone"])]);
    testkit::type_ascii("Good morn", 30);
    assert!(
        rig.wait_ghost(true, 5_000),
        "ghost did not show: {}",
        rig.explain()
    );
    // 像真人一样按住 Alt 一小会儿再松开（一整批同时发出去时，Alt 抬起排在我们补的遮罩键前面，真人做不到这么快）
    testkit::chord_hold(VK_MENU, VK_RIGHT, 80);
    assert!(
        rig.wait_text("Good morning", 3_000),
        "word accept failed: {}",
        rig.explain()
    );
    std::thread::sleep(std::time::Duration::from_millis(100));
    assert!(
        !testkit::modifier_down(VK_MENU),
        "Alt is stuck down after accepting a word"
    );
    // 剩下的词接着显示
    assert!(
        rig.wait_ghost(true, 2_000),
        "rest of the suggestion not shown: {}",
        rig.explain()
    );
    // 菜单没被激活：再打的字进了编辑框
    std::thread::sleep(std::time::Duration::from_millis(300));
    testkit::type_ascii("x", 0);
    assert!(
        rig.wait_text("Good morningx", 2_000),
        "typing after Alt+Right did not reach the edit box (menu active?): {}",
        rig.explain()
    );
}

#[test]
#[ignore = "needs a Windows desktop session (CI runs it explicitly)"]
fn hook_is_reinstalled_after_windows_drops_it() {
    let rig = Rig::start(&[("Hi the", "re", &["re"])]);
    let tid = testkit::wait_until(2_000, || rig.stats.thread_id.load(Ordering::SeqCst) != 0);
    assert!(tid, "no hook thread id");
    let tid = rig.stats.thread_id.load(Ordering::SeqCst);
    // 模拟系统静默摘掉钩子
    WinHook::drop_silently(tid);
    std::thread::sleep(std::time::Duration::from_millis(1500));
    let seen = rig.stats.key_events.load(Ordering::SeqCst);
    testkit::type_ascii("a", 0);
    assert!(rig.wait_text("a", 2_000));
    std::thread::sleep(std::time::Duration::from_millis(200));
    assert_eq!(
        rig.stats.key_events.load(Ordering::SeqCst),
        seen,
        "hook still sees keys after being dropped"
    );
    // runner 每 5 秒的检查发现并重装
    assert!(
        testkit::wait_until(12_000, || rig.stats.reinstalls.load(Ordering::SeqCst) >= 1),
        "hook was not reinstalled: {}",
        rig.explain()
    );
    // 重装后整个流程照常
    testkit::type_ascii("Hi the", 30);
    assert!(
        rig.wait_ghost(true, 5_000),
        "ghost did not show after reinstall: {}",
        rig.explain()
    );
    testkit::tap(VK_TAB);
    assert!(
        rig.wait_text("aHi there", 3_000),
        "accept after reinstall failed: {}",
        rig.explain()
    );
}

/// 中文输入法（微软拼音）下的完整流程。runner 上要先加中文语言（CI 的一个步骤），没有就跳过。
/// 不稳定的话不拦合并：CI 里和别的桌面测试分开跑。
#[test]
#[ignore = "needs a Windows desktop session with Microsoft Pinyin (CI runs it explicitly)"]
fn zh_ime_composition_blocks_and_commit_shows() {
    let Some(zh) = testkit::layout_for(0x0804) else {
        println!("SKIP: no zh-CN keyboard layout installed");
        return;
    };
    let rig = Rig::start(&[("你好", "，世界", &["，", "世界"])]);
    assert!(
        testkit::switch_layout(rig.main, zh),
        "could not switch notepad to zh-CN"
    );
    std::thread::sleep(std::time::Duration::from_millis(300));
    // 打拼音：组字中，不出灰字
    testkit::type_ascii("nihao", 40);
    std::thread::sleep(std::time::Duration::from_millis(900));
    let d = rig.diag();
    println!(
        "while composing: ghost={} diag={:?}",
        testkit::visible(rig.ghost),
        d
    );
    assert!(
        !testkit::visible(rig.ghost),
        "ghost shown while composing: {}",
        rig.explain()
    );
    // 空格上屏 → 停顿后出灰字 → Tab 写进去
    testkit::tap(0x20);
    assert!(
        rig.wait_text("你好", 3_000),
        "pinyin did not commit: {}",
        rig.explain()
    );
    assert!(
        rig.wait_ghost(true, 5_000),
        "ghost did not show after commit: {}",
        rig.explain()
    );
    testkit::tap(VK_TAB);
    assert!(
        rig.wait_text("你好，世界", 3_000),
        "accept under zh IME failed: {}",
        rig.explain()
    );
    let ins = rig.diag().and_then(|d| d.insert).expect("insert report");
    println!(
        "insert under zh IME: {:?}; input source {:?}",
        ins,
        rig.diag().map(|d| (d.input_source, d.ime_cjk))
    );
    assert_eq!(ins.verify.code(), "ok");
}
