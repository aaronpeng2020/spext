//! 主应用和键盘扩展是两个进程，同时打开 App Group 里的同一个 `history.db`、`spext.db`。
//! 这里用真的多个进程（测试程序把自己当子进程起几份）同时写：不能有 `SQLITE_BUSY` 报错，一条不少。
//! 库上装了同步触发器（和开着同步的主应用一样），子进程的写入要走触发器。

mod common;

use spext_ffi::history::{HistoryCorrection, HistoryMode, HistoryStore, NewHistoryEntry};
use spext_ffi::lexicon::Lexicon;
use spext_ffi::sync::SyncClient;
use std::process::Command;
use std::sync::Arc;
use std::time::Instant;

const CHILDREN: usize = 4;
const ENTRIES: usize = 150;
const TERM_EVERY: usize = 10;

fn entry(text: String) -> NewHistoryEntry {
    NewHistoryEntry {
        timestamp: 0,
        title: String::new(),
        transcription_text: text.clone(),
        post_processed_text: Some(format!("{text}。")),
        post_process_prompt: None,
        post_process_requested: true,
        source_name: None,
        language: None,
        language_source: None,
        mode: Some(HistoryMode {
            id: "correct".into(),
            name: "听写并校正".into(),
        }),
        correction: Some(HistoryCorrection {
            status: "corrected".into(),
            reason: None,
            latency_ms: Some(1),
        }),
        asr: None,
        translation: None,
    }
}

/// 子进程的身体：没有 `SPEXT_FFI_CHILD` 时什么都不做（正常跑测试时）。
#[test]
fn child_writer() {
    let Ok(dir) = std::env::var("SPEXT_FFI_CHILD") else {
        return;
    };
    let me: usize = std::env::var("SPEXT_FFI_CHILD_N").unwrap().parse().unwrap();
    let dir = std::path::PathBuf::from(dir);
    let history = HistoryStore::open(dir.join("history.db").to_string_lossy().into()).unwrap();
    let lexicon = Lexicon::open(dir.join("spext.db").to_string_lossy().into()).unwrap();
    for i in 0..ENTRIES {
        let e = history
            .add(entry(format!("进程{me}的第{i}句话会画")))
            .unwrap_or_else(|e| panic!("child {me} add {i}: {e}"));
        if i % TERM_EVERY == 0 {
            lexicon
                .add_term(format!("术语{me}x{i}"))
                .unwrap_or_else(|e| panic!("child {me} term {i}: {e}"));
            // 读：要建索引（看别的进程的改动）
            lexicon.hints(format!("进程{me}的会画")).unwrap();
            history.list(0, 5, None).unwrap();
            // 学习：一次事务里写几张表
            lexicon
                .learn_from_edit(
                    e.file_name.clone(),
                    e.transcription_text.clone(),
                    e.final_text.clone(),
                    e.final_text.replace("会画", "会话"),
                )
                .unwrap_or_else(|e| panic!("child {me} learn {i}: {e}"));
        }
        if i % 50 == 25 {
            // 键盘消失时释放连接，下次自动重开
            history.close();
            lexicon.close();
        }
    }
}

#[test]
fn several_processes_write_the_same_databases() {
    let dir = tempfile::tempdir().unwrap();
    let h = dir.path().join("history.db");
    let l = dir.path().join("spext.db");
    // 两个库先建好，装上同步触发器
    HistoryStore::open(h.to_string_lossy().into()).unwrap();
    Lexicon::open(l.to_string_lossy().into()).unwrap();
    let _sync = SyncClient::open(
        Some(h.to_string_lossy().into()),
        Some(l.to_string_lossy().into()),
        dir.path().join("sync.db").to_string_lossy().into(),
        Arc::new(common::UreqTransport::default()),
        None,
        false,
    )
    .unwrap();

    let exe = std::env::current_exe().unwrap();
    let t = Instant::now();
    let children: Vec<_> = (0..CHILDREN)
        .map(|n| {
            Command::new(&exe)
                .args(["--exact", "child_writer", "--nocapture", "--test-threads=1"])
                .env("SPEXT_FFI_CHILD", dir.path())
                .env("SPEXT_FFI_CHILD_N", n.to_string())
                .spawn()
                .unwrap()
        })
        .collect();
    for (n, mut c) in children.into_iter().enumerate() {
        let status = c.wait().unwrap();
        assert!(status.success(), "child {n} failed: {status}");
    }
    eprintln!(
        "{CHILDREN} processes × {ENTRIES} entries in {:?}",
        t.elapsed()
    );

    let history = HistoryStore::open(h.to_string_lossy().into()).unwrap();
    assert_eq!(history.count().unwrap(), (CHILDREN * ENTRIES) as u64);
    let lexicon = Lexicon::open(l.to_string_lossy().into()).unwrap();
    let terms = lexicon.list_terms().unwrap();
    let manual = terms.iter().filter(|t| t.term.starts_with("术语")).count();
    assert_eq!(manual, CHILDREN * ENTRIES / TERM_EVERY);
    // 每个进程都学了「会画 → 会话」：计数是各次之和
    let pair = lexicon
        .list_pairs(false)
        .unwrap()
        .into_iter()
        .find(|p| p.wrong == "会画" && p.right == "会话")
        .expect("learned pair");
    assert_eq!(pair.count, (CHILDREN * ENTRIES / TERM_EVERY) as u64);
    // 库没坏
    let conn = rusqlite::Connection::open(&h).unwrap();
    let ok: String = conn
        .query_row("PRAGMA integrity_check", [], |r| r.get(0))
        .unwrap();
    assert_eq!(ok, "ok");
}
