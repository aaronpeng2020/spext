//! 文字翻译（M4）在真实桌面上的测试（Windows；默认忽略，CI 里显式跑：
//! `cargo test --test translate_desktop -- --ignored --test-threads=1`）。
//!
//! 记事本里打字、选中 → `spext_core::translate::selection::run` 用真的 Windows 实现（UIA 读选区、
//! Ctrl+C / Ctrl+V）和固定的假译文 → 核对记事本里的文字。覆盖：选区替换、翻译期间选区变了不动内容、
//! 没有选中不动、整框模式、模拟复制读选区并还原剪贴板。
//!
//! 每个测试自己启动记事本，结束时按进程号结束它（`Launched` 的 drop）。

#![cfg(windows)]

use spext_assist_win::selection::WinSelection;
use spext_assist_win::testkit::{self, Launched};
use spext_core::translate::selection::{
    self, Config, CopyReason, How, Outcome, SelectionHost, Skip,
};
use spext_core::translate::{Failure, Target};
use std::process::Command;

const VK_SHIFT: u16 = 0x10;
const VK_LEFT: u16 = 0x25;
const VK_END: u16 = 0x23;

const LINE: &str = "keep this. hello world";
const FAKE: &str = "Ni hao shijie";

struct Pad {
    _notepad: Launched,
    edit: isize,
}

impl Drop for Pad {
    fn drop(&mut self) {
        testkit::release_modifiers();
    }
}

impl Pad {
    fn start() -> Pad {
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
        testkit::type_ascii(LINE, 15);
        let pad = Pad {
            _notepad: notepad,
            edit,
        };
        assert!(
            testkit::wait_until(3_000, || pad.text() == LINE),
            "typing failed: {:?}",
            pad.text()
        );
        pad
    }

    fn text(&self) -> String {
        testkit::window_text(self.edit)
    }

    /// 选中行末的 `n` 个字（Shift+←）。
    fn select_last(&self, n: usize) {
        testkit::key_down(VK_SHIFT);
        for _ in 0..n {
            testkit::tap(VK_LEFT);
        }
        testkit::key_up(VK_SHIFT);
        std::thread::sleep(std::time::Duration::from_millis(150));
    }
}

fn zh(_: &str) -> Target {
    Target::parse("zh-Hans").unwrap()
}

#[test]
#[ignore = "needs a Windows desktop session (CI runs it explicitly)"]
fn replaces_the_selection_with_the_translation() {
    let pad = Pad::start();
    pad.select_last("hello world".len());
    let mut host = WinSelection::new();
    let snap = host.read(false).expect("read the selection");
    println!("snapshot: {snap:?}");
    let out = selection::run(&mut host, &Config::default(), zh, |src, _| {
        assert_eq!(src, "hello world");
        Ok(FAKE.to_string())
    });
    println!("outcome: {out:?}");
    assert!(
        matches!(
            out,
            Outcome::Replaced {
                how: How::Selection | How::Copied,
                ..
            }
        ),
        "{out:?}"
    );
    assert!(
        testkit::wait_until(2_000, || pad.text() == format!("keep this. {FAKE}")),
        "text after replace: {:?}",
        pad.text()
    );
}

#[test]
#[ignore = "needs a Windows desktop session (CI runs it explicitly)"]
fn a_selection_that_changes_while_translating_is_left_alone() {
    let pad = Pad::start();
    pad.select_last("hello world".len());
    let mut host = WinSelection::new();
    let out = selection::run(&mut host, &Config::default(), zh, |_, _| {
        // 用户在等译文时把光标挪走了
        testkit::tap(VK_END);
        std::thread::sleep(std::time::Duration::from_millis(150));
        Ok(FAKE.to_string())
    });
    println!("outcome: {out:?}");
    assert!(
        matches!(
            out,
            Outcome::Copied {
                why: CopyReason::SelectionChanged,
                ..
            }
        ),
        "{out:?}"
    );
    assert_eq!(pad.text(), LINE, "the content must not change");
    assert_eq!(testkit::clipboard_text().as_deref(), Some(FAKE));
}

#[test]
#[ignore = "needs a Windows desktop session (CI runs it explicitly)"]
fn nothing_selected_does_nothing_and_failures_change_nothing() {
    let pad = Pad::start();
    let mut host = WinSelection::new();
    let out = selection::run(&mut host, &Config::default(), zh, |_, _| {
        panic!("must not translate without a selection")
    });
    assert_eq!(out, Outcome::Skipped(Skip::NothingSelected));
    assert_eq!(pad.text(), LINE);

    pad.select_last(5);
    let out = selection::run(&mut host, &Config::default(), zh, |_, _| {
        Err(Failure::Timeout)
    });
    assert!(
        matches!(
            out,
            Outcome::Failed {
                failure: Failure::Timeout,
                ..
            }
        ),
        "{out:?}"
    );
    assert_eq!(pad.text(), LINE);
}

#[test]
#[ignore = "needs a Windows desktop session (CI runs it explicitly)"]
fn whole_field_mode_replaces_everything_or_nothing() {
    let pad = Pad::start();
    let mut host = WinSelection::new();
    let snap = host.read(true).expect("read the field");
    println!(
        "value={:?} reported_len={:?} selection={:?}",
        snap.value, snap.reported_len, snap.selection
    );
    let cfg = Config {
        whole_field_when_empty: true,
        ..Config::default()
    };
    let out = selection::run(&mut host, &cfg, zh, |src, _| {
        assert_eq!(src, LINE);
        Ok(FAKE.to_string())
    });
    println!("outcome: {out:?}");
    match out {
        Outcome::Replaced {
            how: How::WholeField,
            ..
        } => assert!(
            testkit::wait_until(2_000, || pad.text() == FAKE),
            "text after replace: {:?}",
            pad.text()
        ),
        // 记事本没有提供可靠的整框长度：不翻译，不动内容
        Outcome::Skipped(Skip::NothingSelected) => assert_eq!(pad.text(), LINE),
        other => panic!("unexpected outcome {other:?}; text {:?}", pad.text()),
    }
}

#[test]
#[ignore = "needs a Windows desktop session (CI runs it explicitly)"]
fn copying_reads_the_selection_and_restores_the_clipboard() {
    let pad = Pad::start();
    pad.select_last("hello world".len());
    assert!(testkit::set_clipboard_text("user's clipboard"));
    let mut host = WinSelection::new();
    let copied = host.copy_selection();
    println!("copied: {copied:?}");
    assert_eq!(copied, selection::Copied::Text("hello world".into()));
    assert_eq!(
        testkit::clipboard_text().as_deref(),
        Some("user's clipboard"),
        "the clipboard was not restored"
    );
    assert_eq!(pad.text(), LINE);
}
