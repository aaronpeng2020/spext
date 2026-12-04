//! 测试共用：起一个真的服务端进程（只监听 127.0.0.1、随机端口、临时目录里的库），用完按进程号确认退出；
//! 进程内的服务端加会出错的网络（随机化测试用）。

#![allow(clippy::type_complexity)]
#![allow(dead_code)]

use spext_sync::transport::{RawClient, RawRequest, RawResponse};
use spext_sync_server::service::{Request, Service};
use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub struct ServerProcess {
    pub child: Child,
    pub url: String,
    pub db: PathBuf,
    pub pid: u32,
}

impl ServerProcess {
    pub fn start(db: &Path, extra: &[&str]) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_spext-sync-server"))
            .args(["--listen", "127.0.0.1:0", "--db"])
            .arg(db)
            .args(extra)
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .expect("start spext-sync-server");
        let stdout = child.stdout.take().expect("stdout");
        let mut line = String::new();
        BufReader::new(stdout)
            .read_line(&mut line)
            .expect("read first line");
        let url = line
            .trim()
            .rsplit(' ')
            .next()
            .filter(|u| u.starts_with("http://127.0.0.1:"))
            .unwrap_or_else(|| panic!("unexpected first line: {line:?}"))
            .to_string();
        let pid = child.id();
        ServerProcess {
            child,
            url,
            db: db.to_path_buf(),
            pid,
        }
    }

    /// 停掉并确认这个进程号已经退出。
    pub fn stop(&mut self) {
        let _ = self.child.kill();
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            match self.child.try_wait() {
                Ok(Some(_)) => return,
                Ok(None) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(20))
                }
                other => panic!("server pid {} did not exit: {other:?}", self.pid),
            }
        }
    }
}

impl Drop for ServerProcess {
    fn drop(&mut self) {
        if let Ok(None) = self.child.try_wait() {
            self.stop();
        }
    }
}

/// 进程内调服务端，可以注入网络故障。
pub struct InProc {
    pub svc: Arc<Service>,
    /// 接下来这么多个请求在到达服务端之前失败
    pub fail_before: AtomicU32,
    /// 接下来这么多个请求服务端处理了，但响应丢了
    pub fail_after: AtomicU32,
    pub log: Mutex<Vec<String>>,
}

impl InProc {
    pub fn new(svc: Arc<Service>) -> Self {
        Self {
            svc,
            fail_before: AtomicU32::new(0),
            fail_after: AtomicU32::new(0),
            log: Mutex::new(vec![]),
        }
    }
}

fn take(a: &AtomicU32) -> bool {
    loop {
        let v = a.load(Ordering::SeqCst);
        if v == 0 {
            return false;
        }
        if a.compare_exchange(v, v - 1, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
        {
            return true;
        }
    }
}

impl RawClient for InProc {
    fn send(&self, _base: &str, req: &RawRequest) -> Result<RawResponse, String> {
        if take(&self.fail_before) {
            return Err("simulated: connection refused".into());
        }
        let (path, query) = req.path.split_once('?').unwrap_or((&req.path, ""));
        let headers: HashMap<String, String> = req
            .headers
            .iter()
            .map(|(k, v)| (k.to_ascii_lowercase(), v.clone()))
            .collect();
        let r = self.svc.handle(&Request {
            method: req.method.to_string(),
            path: path.to_string(),
            query: query.to_string(),
            headers,
            body: req.body.clone().unwrap_or_default(),
            ip: "127.0.0.1".parse().unwrap(),
        });
        if take(&self.fail_after) {
            return Err("simulated: connection reset after the server handled the request".into());
        }
        Ok(RawResponse {
            status: r.status,
            retry_after: r.retry_after,
            body: r.body,
        })
    }
}

/// 一台模拟设备的本地库：真实的 spext.db（spext-core 建）和 history.db（Handy 的表结构）。
pub struct DeviceFiles {
    pub dir: tempfile::TempDir,
}

impl DeviceFiles {
    pub fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        spext_core::lexicon::store::Store::open(&dir.path().join("spext.db")).unwrap();
        let h = rusqlite::Connection::open(dir.path().join("history.db")).unwrap();
        h.execute_batch(spext_sync::local::history::HANDY_SCHEMA_FOR_TESTS)
            .unwrap();
        // 应用启动时会做的：建同步表和触发器（同步没开时触发器不记）
        spext_sync::hooks::install_history(&h).unwrap();
        let l = rusqlite::Connection::open(dir.path().join("spext.db")).unwrap();
        spext_sync::hooks::install_lexicon(&l).unwrap();
        Self { dir }
    }

    pub fn paths(&self) -> spext_sync::Paths {
        spext_sync::Paths {
            history: Some(self.dir.path().join("history.db")),
            lexicon: Some(self.dir.path().join("spext.db")),
            state: self.dir.path().join("sync.db"),
        }
    }

    pub fn store(&self) -> spext_core::lexicon::store::Store {
        spext_core::lexicon::store::Store::open(&self.dir.path().join("spext.db")).unwrap()
    }

    pub fn history(&self) -> rusqlite::Connection {
        rusqlite::Connection::open(self.dir.path().join("history.db")).unwrap()
    }
}

/// 一台设备上用户看得到的数据（比较各设备是否一致用）。
#[derive(Debug, Clone, PartialEq)]
pub struct Snapshot {
    /// 词、来源、使用次数之和
    pub terms: Vec<(String, String, u64)>,
    /// 错词、对词、确认、禁用、次数之和、否定之和、样例
    pub pairs: Vec<(
        String,
        String,
        bool,
        bool,
        u64,
        u64,
        Vec<String>,
        Vec<String>,
    )>,
    pub accepted: Vec<String>,
    /// 原文、收藏、输出、模式、改后文本
    pub entries: Vec<(String, bool, Option<String>, Option<String>, Option<String>)>,
}

pub fn snapshot(files: &DeviceFiles) -> Snapshot {
    let store = files.store();
    let mut terms: Vec<_> = store
        .list_terms()
        .unwrap()
        .into_iter()
        .map(|t| (t.term, format!("{:?}", t.source), t.uses))
        .collect();
    terms.sort();
    let mut pairs: Vec<_> = store
        .list_pairs()
        .unwrap()
        .into_iter()
        .map(|p| {
            let mut ex = p.examples.clone();
            ex.sort();
            let mut cex = p.counter_examples.clone();
            cex.sort();
            (
                p.wrong,
                p.right,
                p.confirmed,
                p.disabled,
                p.count,
                p.rejected,
                ex,
                cex,
            )
        })
        .collect();
    pairs.sort_by(|a, b| (&a.0, &a.1).cmp(&(&b.0, &b.1)));
    let h = files.history();
    let mut accepted: Vec<String> = rusqlite::Connection::open(files.dir.path().join("spext.db"))
        .unwrap()
        .prepare("SELECT text FROM autocomplete_accepted")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    accepted.sort();
    let mut entries: Vec<_> = h
        .prepare(
            "SELECT h.transcription_text, h.saved, h.post_processed_text, m.mode_id, e.edited_text
             FROM transcription_history h
             LEFT JOIN spext_entry_modes m ON m.file_name = h.file_name
             LEFT JOIN spext_entry_edits e ON e.file_name = h.file_name AND e.deleted = 0",
        )
        .unwrap()
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)? != 0,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
            ))
        })
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    entries.sort_by(
        |a: &(String, bool, Option<String>, Option<String>, Option<String>), b| a.0.cmp(&b.0),
    );
    Snapshot {
        terms,
        pairs,
        accepted,
        entries,
    }
}

/// 像 Handy 那样存一条历史，再像 SPEXT 那样记模式。
pub fn add_entry(h: &rusqlite::Connection, file: &str, ts: i64, text: &str) {
    h.execute(
        "INSERT INTO transcription_history (file_name, timestamp, saved, title, transcription_text, post_processed_text, post_process_requested)
         VALUES (?1, ?2, 0, ?3, ?4, ?5, 1)",
        rusqlite::params![file, ts, format!("title {ts}"), text, format!("{text}。")],
    )
    .unwrap();
    h.execute(
        "INSERT OR REPLACE INTO spext_entry_modes (file_name, mode_id, mode_name) VALUES (?1, 'correct', '听写并校正')",
        [file],
    )
    .unwrap();
}
