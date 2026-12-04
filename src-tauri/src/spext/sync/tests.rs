//! 同步接进应用的集成测试（M5 工作包 2）。
//!
//! 每台「设备」一个临时目录：`history.db` 用 Handy 自己的迁移（`HistoryManager::apply_migrations`）加 SPEXT 的
//! `history::open_at` 建，`spext.db` 用 `spext_core::lexicon::Store::open` 建；后台同步线程是应用里的那个（[`SyncHandle`]），
//! 只是 `Host` 换成内存的、密钥放 [`MemoryStore`]（不碰真实的钥匙串）。服务端是真的 `spext-sync-server` 进程
//! （127.0.0.1、随机端口，测试结束按进程号确认退出）。
//!
//! 写库走应用自己的函数（`entries::write_edit`、`history::record_in`、`translate::record_in`、`Store` 的加词、
//! `learn::apply`、`add_accepted`、`retention::cleanup`、模式的 `DocProvider`）。Handy 的写库方法（`insert_entry`、
//! `delete_entry`、`cleanup_by_time`）要 `AppHandle` 发事件，测试里用**和它们一样的 SQL**；手动删除和它一样先调钩子。

use super::docs::{AppDocs, MemoryData};
use super::secret::{MemoryStore, SecretStore};
use super::service::{Config, Host, Reply, Request, SyncHandle, SyncView};
use super::settings::SyncSettings;
use crate::settings::LLMPrompt;
use crate::spext::entries::{self, HistoryFilter};
use crate::spext::modes::{Mode, ModeRef};
use crate::spext::translate::TranslationRecord;
use rusqlite::{params, Connection};
use spext_core::lexicon::{learn, Source, Store};
use std::collections::BTreeSet;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

// ---------------------------------------------------------------------------
// 参考服务端进程
// ---------------------------------------------------------------------------

/// 服务端可执行文件：`SPEXT_SYNC_SERVER_BIN` 指定，没指定就编一次 `server/`（只编一次）。
fn server_bin() -> &'static Path {
    static BIN: OnceLock<PathBuf> = OnceLock::new();
    BIN.get_or_init(|| {
        if let Ok(p) = std::env::var("SPEXT_SYNC_SERVER_BIN") {
            return PathBuf::from(p);
        }
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("server");
        let target = root.join("target");
        let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
        let status = Command::new(cargo)
            .args(["build", "--quiet", "--locked", "--bin", "spext-sync-server"])
            .arg("--manifest-path")
            .arg(root.join("Cargo.toml"))
            .arg("--target-dir")
            .arg(&target)
            .status()
            .expect("run cargo build for the sync server");
        assert!(status.success(), "building spext-sync-server failed");
        let exe = if cfg!(windows) {
            "spext-sync-server.exe"
        } else {
            "spext-sync-server"
        };
        target.join("debug").join(exe)
    })
}

struct Server {
    child: Child,
    url: String,
    _dir: tempfile::TempDir,
}

impl Server {
    fn start() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let mut child = Command::new(server_bin())
            .args(["--listen", "127.0.0.1:0", "--db"])
            .arg(dir.path().join("server.db"))
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("start spext-sync-server");
        let mut line = String::new();
        BufReader::new(child.stdout.take().unwrap())
            .read_line(&mut line)
            .unwrap();
        let url = line
            .trim()
            .rsplit(' ')
            .next()
            .filter(|u| u.starts_with("http://127.0.0.1:"))
            .unwrap_or_else(|| panic!("unexpected first line: {line:?}"))
            .to_string();
        Server {
            child,
            url,
            _dir: dir,
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let pid = self.child.id();
        let _ = self.child.kill();
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            match self.child.try_wait() {
                Ok(Some(_)) => return,
                Ok(None) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(20))
                }
                other => panic!("sync server pid {pid} did not exit: {other:?}"),
            }
        }
    }
}

// ---------------------------------------------------------------------------
// 一台设备
// ---------------------------------------------------------------------------

#[derive(Default)]
struct TestHost {
    settings: Mutex<SyncSettings>,
    data: MemoryData,
    applied: Mutex<BTreeSet<String>>,
    alerts: Mutex<Vec<Option<String>>>,
}

impl Host for TestHost {
    fn load_settings(&self) -> SyncSettings {
        self.settings.lock().unwrap().clone()
    }
    fn save_settings(&self, s: &SyncSettings) {
        *self.settings.lock().unwrap() = s.clone();
    }
    fn docs(&self) -> Option<Box<dyn spext_sync::docs::DocProvider>> {
        Some(Box::new(AppDocs(self.data.clone())))
    }
    fn applied(&self, changed: &BTreeSet<String>) {
        self.applied.lock().unwrap().extend(changed.iter().cloned());
    }
    fn status(&self, _view: &SyncView) {}
    fn alert(&self, stopped: Option<&str>) {
        self.alerts.lock().unwrap().push(stopped.map(String::from));
    }
}

fn mode(id: &str, name: &str) -> Mode {
    Mode {
        id: id.into(),
        name: name.into(),
        enabled: true,
        activation: None,
        model: None,
        post_process: false,
        prompt_id: None,
        target_language: None,
        updated_at: 1,
    }
}

/// 用应用自己的建库代码建两个库（和 M4 的应用打开后一样：没有同步表）。
fn create_dbs(dir: &Path) {
    let mut c = Connection::open(dir.join("history.db")).unwrap();
    crate::managers::history::HistoryManager::apply_migrations(&mut c).unwrap();
    crate::spext::history::open_at(&dir.join("history.db")).unwrap();
    Store::open(&dir.join("spext.db")).unwrap();
    std::fs::create_dir_all(dir.join("recordings")).unwrap();
}

struct Device {
    dir: tempfile::TempDir,
    cfg: Config,
    host: Arc<TestHost>,
    secrets: Arc<MemoryStore>,
    handle: Arc<SyncHandle>,
    store: Store,
}

impl Device {
    fn new(name: &str) -> Self {
        let dir = tempfile::tempdir().unwrap();
        create_dbs(dir.path());
        let mut cfg = Config::new(dir.path());
        cfg.tick = Duration::from_millis(100);
        cfg.periodic = Duration::from_secs(3600);
        cfg.startup_delay = Duration::ZERO;
        cfg.debounce = Duration::from_millis(50);
        cfg.http_timeout = Duration::from_secs(20);
        cfg.platform = "test".into();
        let host = Arc::new(TestHost::default());
        host.settings.lock().unwrap().device_name = name.into();
        {
            let mut d = host.data.0.lock().unwrap();
            d.0 = vec![
                mode("transcribe", "听写"),
                mode("transcribe_with_post_process", "听写并校正"),
            ];
            d.1 = vec![LLMPrompt {
                id: "default_improve_transcriptions".into(),
                name: "Improve Transcriptions".into(),
                prompt: "Clean ${output}".into(),
            }];
        }
        let secrets = Arc::new(MemoryStore::default());
        let store = Store::open(&dir.path().join("spext.db")).unwrap();
        let handle = SyncHandle::start(cfg.clone(), host.clone(), secrets.clone());
        Device {
            dir,
            cfg,
            host,
            secrets,
            handle,
            store,
        }
    }

    /// 像应用重启一样重开同步线程（设置、密钥、库都留着）。
    fn restart(&mut self) {
        self.handle.shutdown(Duration::from_secs(5));
        self.handle.join();
        self.handle = SyncHandle::start(self.cfg.clone(), self.host.clone(), self.secrets.clone());
    }

    fn hist(&self) -> Connection {
        crate::spext::history::open_at(&self.cfg.history_db).unwrap()
    }

    fn call(&self, req: Request) -> Reply {
        self.handle
            .call(req)
            .unwrap_or_else(|e| panic!("sync request failed: {e:?}"))
    }

    fn view(&self) -> SyncView {
        match self.call(Request::Status) {
            Reply::View(v) => v,
            other => panic!("{other:?}"),
        }
    }

    fn sync(&self) -> SyncView {
        match self.call(Request::SyncNow) {
            Reply::View(v) => {
                assert!(v.error.is_none(), "sync error: {:?}", v.error);
                v
            }
            other => panic!("{other:?}"),
        }
    }

    fn start(&self, server: &str) {
        self.call(Request::Start {
            server: server.into(),
            invite: None,
            device_name: String::new(),
        });
    }

    fn link(&self) -> String {
        match self.call(Request::Pairing) {
            Reply::Pairing(p) => p.link,
            other => panic!("{other:?}"),
        }
    }

    fn join(&self, link: &str, upload_existing: bool) -> super::service::JoinPreviewView {
        let preview = match self.call(Request::PreviewJoin {
            text: link.into(),
            server: None,
            device_name: String::new(),
        }) {
            Reply::Preview(p) => p,
            other => panic!("{other:?}"),
        };
        self.call(Request::ConfirmJoin { upload_existing });
        preview
    }

    /// 一条听写（Handy 的 `save_entry` 写的行 + SPEXT 记的模式）。录音文件也放进录音目录。
    fn dictate(&self, file: &str, ts: i64, text: &str) {
        std::fs::write(self.cfg.recordings.join(file), b"RIFF").unwrap();
        let conn = self.hist();
        // 和 HistoryManager::insert_entry 一样的语句
        conn.execute(
            "INSERT INTO transcription_history (
                file_name, timestamp, saved, title, transcription_text, post_processed_text,
                post_process_prompt, post_process_requested, source_name, language, language_source
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                file,
                ts,
                false,
                format!("Recording {ts}"),
                text,
                format!("{text}。"),
                Option::<String>::None,
                true,
                Option::<String>::None,
                "zh",
                "detected"
            ],
        )
        .unwrap();
        crate::spext::history::record_in(
            &conn,
            file,
            &ModeRef {
                id: "transcribe_with_post_process".into(),
                name: "听写并校正".into(),
            },
        )
        .unwrap();
    }

    /// 用户在历史面板删一条：和 `HistoryManager::delete_entry` 一样（删录音、调钩子、删行）。
    fn delete_by_user(&self, file: &str) {
        let _ = std::fs::remove_file(self.cfg.recordings.join(file));
        let conn = self.hist();
        super::entry_deleted(&conn, file);
        conn.execute(
            "DELETE FROM transcription_history WHERE file_name = ?1",
            [file],
        )
        .unwrap();
    }

    /// Handy 按时间清理（`cleanup_by_time` → `delete_entries_and_files`）：删行和录音，不调钩子。
    fn retention_cleanup(&self, file: &str) {
        let conn = self.hist();
        conn.execute(
            "DELETE FROM transcription_history WHERE id = (SELECT id FROM transcription_history WHERE file_name = ?1)",
            [file],
        )
        .unwrap();
        let _ = std::fs::remove_file(self.cfg.recordings.join(file));
    }

    fn page(&self) -> entries::SpextHistoryPage {
        entries::page_in(
            &self.hist(),
            &self.cfg.recordings,
            None,
            100,
            &HistoryFilter::default(),
        )
        .unwrap()
    }

    fn texts(&self) -> Vec<String> {
        let mut v: Vec<String> = self
            .page()
            .entries
            .into_iter()
            .map(|e| e.transcription_text)
            .collect();
        v.sort();
        v
    }

    fn terms(&self) -> Vec<String> {
        let mut v: Vec<String> = self
            .store
            .list_terms()
            .unwrap()
            .into_iter()
            .map(|t| t.term)
            .collect();
        v.sort();
        v
    }

    fn wait_until(&self, what: &str, mut f: impl FnMut(&Device) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(20);
        while !f(self) {
            assert!(Instant::now() < deadline, "timed out waiting for {what}");
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        self.handle.shutdown(Duration::from_secs(5));
        self.handle.join();
    }
}

fn sync_objects(conn: &Connection) -> Vec<String> {
    conn.prepare(
        "SELECT type || ':' || name FROM sqlite_master WHERE name LIKE 'spext_sync%' ORDER BY name",
    )
    .unwrap()
    .query_map([], |r| r.get(0))
    .unwrap()
    .collect::<rusqlite::Result<Vec<_>>>()
    .unwrap()
}

fn triggers(conn: &Connection) -> usize {
    conn.query_row(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'trigger'",
        [],
        |r| r.get::<_, i64>(0),
    )
    .unwrap() as usize
}

// ---------------------------------------------------------------------------
// 测试
// ---------------------------------------------------------------------------

#[test]
fn two_devices_share_every_kind_of_data_through_the_app() {
    let server = Server::start();
    let a = Device::new("A");
    let b = Device::new("B");

    // A 在开同步之前就有的数据（M4 的用户）
    a.dictate("handy-1000.wav", 1_000, "把这个会画存一下");
    a.dictate("handy-1001.wav", 1_001, "你好世界");
    {
        let conn = a.hist();
        entries::write_edit(
            &conn,
            "handy-1000.wav",
            "把这个会话存一下",
            entries::SOURCE_HISTORY,
        )
        .unwrap();
        crate::spext::translate::record_in(
            &conn,
            "handy-1001.wav",
            Some(&TranslationRecord {
                target: "en".into(),
                source_lang: Some("zh-Hans".into()),
                status: "translated".into(),
                reason: None,
                latency_ms: Some(300),
                corrected: false,
            }),
        )
        .unwrap();
        conn.execute(
            "UPDATE transcription_history SET post_processed_text = 'Hello world' WHERE file_name = 'handy-1001.wav'",
            [],
        )
        .unwrap();
    }
    a.store.add_term("科大讯飞", Source::Manual).unwrap();
    // 学到改正对（历史面板改字之后应用走的就是这两步）
    let analysis = learn::analyze_in(
        &a.store,
        "把这个会画存一下",
        "把这个会画存一下",
        "把这个会话存一下",
    )
    .unwrap();
    let report = learn::apply(&a.store, "handy-1000.wav", &analysis).unwrap();
    assert!(!report.learned.is_empty(), "{report:?}");
    a.store
        .add_accepted("好的，明天见", "Notes", 1_000)
        .unwrap();
    {
        let mut d = a.host.data.0.lock().unwrap();
        let mut m = mode("mode_custom", "会议纪要");
        m.post_process = true;
        m.prompt_id = Some("p_meeting".into());
        m.enabled = false;
        m.model = Some("local".into());
        d.0.push(m);
        d.1.push(LLMPrompt {
            id: "p_meeting".into(),
            name: "会议".into(),
            prompt: "整理成纪要：${output}".into(),
        });
    }

    a.start(&server.url);
    a.sync();
    assert_eq!(a.view().state, "idle");

    // B 也有自己的数据；加入前先预览
    b.dictate("handy-2000.wav", 2_000, "B 的第一条");
    let preview = b.join(&a.link(), true);
    assert_eq!(preview.host, "127.0.0.1");
    assert!(!preview.secure);
    assert!(preview.local_records >= 1, "{preview:?}");
    b.sync();
    a.sync();
    b.sync();

    // B 上用应用自己的读取代码读到一样的东西
    assert_eq!(
        b.texts(),
        vec!["B 的第一条", "你好世界", "把这个会画存一下"]
    );
    let page = b.page();
    let extra = |f: &str| {
        page.extras
            .iter()
            .find(|x| x.file_name == f)
            .unwrap()
            .clone()
    };
    assert_eq!(
        extra("handy-1000.wav").edited_text.as_deref(),
        Some("把这个会话存一下")
    );
    assert!(!extra("handy-1000.wav").audio, "录音不同步");
    assert!(extra("handy-2000.wav").audio);
    let b_device = b.view().device_id;
    let files: Vec<String> = page.extras.iter().map(|x| x.file_name.clone()).collect();
    let remote = super::remote_entries_in(&b.hist(), &files, &b_device).unwrap();
    assert!(remote.contains("handy-1000.wav") && remote.contains("handy-1001.wav"));
    assert!(!remote.contains("handy-2000.wav"));
    let conn = b.hist();
    assert_eq!(
        crate::spext::history::mode_in(&conn, "handy-1000.wav")
            .unwrap()
            .map(|m| m.id),
        Some("transcribe_with_post_process".to_string())
    );
    let t = crate::spext::translate::read_in(&conn, "handy-1001.wav")
        .unwrap()
        .unwrap();
    assert_eq!((t.target.as_str(), t.status.as_str()), ("en", "translated"));
    let translated = page
        .entries
        .iter()
        .find(|e| e.file_name == "handy-1001.wav")
        .unwrap();
    assert_eq!(
        translated.post_processed_text.as_deref(),
        Some("Hello world")
    );
    assert!(b.terms().contains(&"科大讯飞".to_string()));
    let pair = b
        .store
        .list_pairs()
        .unwrap()
        .into_iter()
        .find(|p| p.wrong == "会画" && p.right == "会话")
        .expect("learned pair synced");
    assert!(pair.count >= 1);
    let accepted: Vec<String> = b
        .store
        .accepted_since(0)
        .unwrap()
        .into_iter()
        .map(|r| r.1)
        .collect();
    assert_eq!(accepted, vec!["好的，明天见".to_string()]);
    {
        let d = b.host.data.0.lock().unwrap();
        let m = d.0.iter().find(|m| m.id == "mode_custom").unwrap();
        assert_eq!(m.name, "会议纪要");
        assert!(m.post_process);
        assert_eq!(m.prompt_id.as_deref(), Some("p_meeting"));
        // 设备相关的不同步：B 上新来的模式用自己的默认值
        assert!(m.enabled);
        assert!(m.model.is_none());
        assert!(d
            .1
            .iter()
            .any(|p| p.id == "p_meeting" && p.prompt.contains("纪要")));
    }
    let applied = b.host.applied.lock().unwrap().clone();
    for c in ["entry", "term", "pair", "accepted", "mode", "prompt"] {
        assert!(
            applied.contains(c),
            "{c} not reported as changed: {applied:?}"
        );
    }
    // A 也拿到了 B 的
    assert_eq!(a.texts().len(), 3);

    // 否定：B 上否定了这个改正对（`learn` 的 reject 就是这一步），A 上的否定次数跟着变
    b.store.bump_pair(&pair.id, 0, 1).unwrap();
    // 不用手动同步：后台线程发现有待推送的就推
    b.wait_until("B pushed the rejection", |d| d.view().pending_push == 0);
    a.sync();
    let pair_a = a
        .store
        .list_pairs()
        .unwrap()
        .into_iter()
        .find(|p| p.wrong == "会画")
        .unwrap();
    assert_eq!(pair_a.rejected, 1);

    // 改一条：A 改了模式名字、改了一条历史的改后文本
    {
        let mut d = a.host.data.0.lock().unwrap();
        d.0.iter_mut().find(|m| m.id == "mode_custom").unwrap().name = "周会纪要".into();
    }
    entries::write_edit(
        &a.hist(),
        "handy-1001.wav",
        "Hello, world!",
        entries::SOURCE_HISTORY,
    )
    .unwrap();
    a.sync();
    b.sync();
    let d = b.host.data.0.lock().unwrap().clone();
    assert_eq!(
        d.0.iter().find(|m| m.id == "mode_custom").unwrap().name,
        "周会纪要"
    );
    let page = b.page();
    assert_eq!(
        page.extras
            .iter()
            .find(|x| x.file_name == "handy-1001.wav")
            .unwrap()
            .edited_text
            .as_deref(),
        Some("Hello, world!")
    );
}

#[test]
fn retention_stays_local_and_user_deletes_propagate_without_touching_other_files() {
    let server = Server::start();
    let a = Device::new("A");
    let b = Device::new("B");
    a.dictate("handy-3000.wav", 3_000, "用户要删的");
    a.dictate("handy-3001.wav", 3_001, "B 按保留期清理的");
    a.dictate("handy-3002.wav", 3_002, "A 按保留期清理的");
    a.dictate("handy-3003.wav", 3_003, "符号链接");
    a.start(&server.url);
    a.sync();
    b.join(&a.link(), true);
    b.sync();
    assert_eq!(b.texts().len(), 4);

    // B 上恰好有同名的录音文件（比如从别处拷来的）、录音目录外有别的文件、目录里有指到外面的符号链接
    std::fs::write(b.cfg.recordings.join("handy-3000.wav"), b"b's copy").unwrap();
    let outside = b.dir.path().join("keep-me.wav");
    std::fs::write(&outside, b"outside").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside, b.cfg.recordings.join("handy-3003.wav")).unwrap();

    // 保留期清理：各自本机忘掉，不传播；SPEXT 的录音清理只删文件
    b.retention_cleanup("handy-3001.wav");
    a.retention_cleanup("handy-3002.wav");
    crate::spext::retention::cleanup(&b.hist(), &b.cfg.recordings, 1, 10_000_000).unwrap();
    // 手动删除：传播
    a.delete_by_user("handy-3000.wav");
    a.delete_by_user("handy-3003.wav");
    a.sync();
    b.sync();
    a.sync();

    assert_eq!(a.texts(), vec!["B 按保留期清理的"]);
    assert_eq!(b.texts(), vec!["A 按保留期清理的"]);
    // B 上被删的条目的录音删了（只在录音目录里删）
    assert!(!b.cfg.recordings.join("handy-3000.wav").exists());
    assert!(outside.exists(), "录音目录外的文件不能被删");
    // 新设备：只有没被用户删的、谁也没忘掉的……忘掉不传播，所以两条都在
    let c = Device::new("C");
    c.join(&a.link(), true);
    c.sync();
    assert_eq!(c.texts(), vec!["A 按保留期清理的", "B 按保留期清理的"]);
}

#[test]
fn with_sync_off_nothing_is_installed_recorded_or_sent() {
    let a = Device::new("A");
    a.dictate("handy-1.wav", 1, "一条");
    a.store.add_term("一个词", Source::Manual).unwrap();
    a.delete_by_user("handy-1.wav");
    a.dictate("handy-2.wav", 2, "又一条");
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!(a.view().state, "off");
    for conn in [a.hist(), Connection::open(&a.cfg.spext_db).unwrap()] {
        assert!(sync_objects(&conn).is_empty(), "{:?}", sync_objects(&conn));
        assert_eq!(triggers(&conn), 0);
    }
    assert!(!a.cfg.state_db.exists(), "同步关着时不建 sync.db");

    // 预览一下加入再取消：不留触发器、不留待推送的
    let link = spext_sync::Pairing {
        server: "https://sync.example.invalid".into(),
        key: spext_sync::SyncKey::generate(),
    }
    .to_link();
    let preview = match a.call(Request::PreviewJoin {
        text: link,
        server: None,
        device_name: String::new(),
    }) {
        Reply::Preview(p) => p,
        other => panic!("{other:?}"),
    };
    assert!(preview.secure);
    assert_eq!(preview.host, "sync.example.invalid");
    // 1 条历史 + 1 个词 + 3 个模式和提示词
    assert_eq!(preview.local_records, 1 + 1 + 3);
    a.call(Request::CancelJoin);
    for conn in [a.hist(), Connection::open(&a.cfg.spext_db).unwrap()] {
        assert_eq!(triggers(&conn), 0);
        let dirty: i64 = conn
            .query_row("SELECT COUNT(*) FROM spext_sync_dirty", [], |r| r.get(0))
            .unwrap();
        assert_eq!(dirty, 0);
    }
    a.store.add_term("取消之后", Source::Manual).unwrap();
    let dirty: i64 = Connection::open(&a.cfg.spext_db)
        .unwrap()
        .query_row("SELECT COUNT(*) FROM spext_sync_dirty", [], |r| r.get(0))
        .unwrap();
    assert_eq!(dirty, 0);
    assert_eq!(a.view().state, "off");
    assert!(a.secrets.is_empty());
}

#[test]
fn an_m4_library_uploads_everything_once_without_loss_or_duplicates() {
    let server = Server::start();
    let a = Device::new("A");
    // M4 版本的库：历史、改后文本、词、联想，都是开同步之前写的（库里没有同步表）
    for i in 0..150 {
        let f = format!("handy-{}.wav", 10_000 + i);
        a.dictate(&f, 10_000 + i, &format!("第 {i} 条"));
        if i % 3 == 0 {
            entries::write_edit(&a.hist(), &f, &format!("改过的第 {i} 条"), "history").unwrap();
        }
    }
    for i in 0..40 {
        a.store
            .add_term(&format!("专有词{i}"), Source::Manual)
            .unwrap();
    }
    for i in 0..10 {
        a.store
            .add_accepted(&format!("接受的联想 {i}"), "Notes", i)
            .unwrap();
    }
    assert!(sync_objects(&a.hist()).is_empty());

    a.start(&server.url);
    a.sync();
    assert_eq!(a.view().pending_push, 0);
    // 每类的条数：150 条历史 + 50 条改后文本 + 40 个词 + 10 条联想，全部有了同步记录（开始同步后后台线程可能已经推过一次，
    // 所以看本机的记账而不是某一次的报告）
    let diag = match a.call(Request::Diagnostics) {
        Reply::Diagnostics(d) => d,
        other => panic!("{other:?}"),
    };
    let synced = |coll: &str| {
        diag.collections
            .iter()
            .find(|c| c.coll == coll)
            .map_or(0, |c| c.synced)
    };
    assert_eq!(
        (
            synced("entry"),
            synced("entry_edit"),
            synced("term"),
            synced("accepted")
        ),
        (150, 50, 40, 10),
        "{diag:?}"
    );
    assert!(diag.collections.iter().all(|c| c.pending_push == 0));
    // 再同步：没有重复推送
    let again = a.sync();
    assert_eq!(again.last_report.as_ref().map_or(1, |r| r.pushed), 0);

    let b = Device::new("B");
    b.join(&a.link(), true);
    b.sync();
    assert_eq!(b.page().entries.len(), 100, "一页 100 条");
    let n: i64 = b
        .hist()
        .query_row("SELECT COUNT(*) FROM transcription_history", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(n, 150);
    let edits: i64 = b
        .hist()
        .query_row(
            "SELECT COUNT(*) FROM spext_entry_edits WHERE deleted = 0",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(edits, 50);
    assert_eq!(b.terms().len(), 40);
    assert_eq!(b.store.accepted_since(0).unwrap().len(), 10);
    // A 再同步：拉到 B 的（B 没有自己的数据），本机不多不少
    a.sync();
    let n: i64 = a
        .hist()
        .query_row("SELECT COUNT(*) FROM transcription_history", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(n, 150);
    assert_eq!(a.terms().len(), 40);
}

#[test]
fn an_unreadable_key_keeps_the_setup_and_can_be_restored_with_the_code() {
    let server = Server::start();
    let mut a = Device::new("A");
    a.start(&server.url);
    a.sync();
    let code = match a.call(Request::Pairing) {
        Reply::Pairing(p) => p.code,
        other => panic!("{other:?}"),
    };
    // 更新应用后钥匙串拒绝了授权
    a.secrets.fail_reads.store(true, Ordering::SeqCst);
    a.restart();
    let v = a.view();
    assert_eq!(v.state, "key_unavailable");
    assert!(a.host.settings.lock().unwrap().enabled, "配置不能悄悄丢掉");
    // 重试：还是读不到
    a.call(Request::RetryKey);
    assert_eq!(a.view().state, "key_unavailable");
    // 别的同步空间的码：不收
    let other = spext_sync::SyncKey::generate().to_code();
    let err = a
        .handle
        .call(Request::RestoreKey { code: other })
        .unwrap_err();
    assert_eq!(err.code, "wrong_space");
    // 这个同步空间的码：存回去，接着同步（不是新设备）
    a.secrets.fail_reads.store(false, Ordering::SeqCst);
    a.store.add_term("恢复后加的", Source::Manual).unwrap();
    a.call(Request::RestoreKey { code });
    a.sync();
    assert_eq!(a.view().state, "idle");
    let devices = match a.call(Request::Devices) {
        Reply::Devices(d) => d,
        other => panic!("{other:?}"),
    };
    assert_eq!(devices.len(), 1, "恢复密钥不算新设备");
}

#[test]
fn a_lost_device_is_revoked_and_the_key_rotated_and_stopping_removes_everything() {
    let server = Server::start();
    let a = Device::new("A");
    let b = Device::new("B");
    let c = Device::new("C");
    a.dictate("handy-1.wav", 1, "A 的");
    a.start(&server.url);
    a.sync();
    let link = a.link();
    b.join(&link, true);
    b.sync();
    c.join(&link, true);
    c.sync();
    let devices = match a.call(Request::Devices) {
        Reply::Devices(d) => d,
        other => panic!("{other:?}"),
    };
    assert_eq!(devices.len(), 3);
    assert!(devices.iter().all(|d| d.verified));
    let c_id = devices
        .iter()
        .find(|d| d.name == "C")
        .map(|d| d.id.clone())
        .unwrap();

    // C 丢了：撤销并换密钥
    let rotation = match a.call(Request::LostDevice { id: Some(c_id) }) {
        Reply::Rotation(r) => r,
        other => panic!("{other:?}"),
    };
    assert!(rotation.old_space_closed);
    assert!(rotation.error.is_none());
    assert_ne!(rotation.pairing.link, link);
    assert!(rotation.pairing.qr_svg.contains("<svg"));
    // 新密钥马上存进了安全存储，旧的删了
    let space = a.host.settings.lock().unwrap().space.clone();
    assert_eq!(
        a.secrets.get(&space).unwrap().as_deref(),
        Some(rotation.pairing.code.as_str())
    );
    assert_eq!(a.secrets.len(), 1);

    // C 和 B 的旧空间关了：自动同步停下、报一次通知，等用户处理
    let r = c.handle.call(Request::SyncNow).unwrap();
    let Reply::View(v) = r else { panic!() };
    assert_eq!(v.state, "stopped");
    let code = v.error.unwrap().code;
    assert!(code == "space_closed" || code == "revoked", "{code}");
    assert_eq!(c.host.alerts.lock().unwrap().len(), 1);
    // B 重新加入新的
    let Reply::View(v) = b.handle.call(Request::SyncNow).unwrap() else {
        panic!()
    };
    assert_eq!(v.state, "stopped");
    b.call(Request::Stop { wipe_server: false });
    b.join(&rotation.pairing.link, true);
    b.sync();
    assert_eq!(b.texts(), vec!["A 的"], "重新加入不会多出重复的");
    assert_eq!(
        b.host.alerts.lock().unwrap().last(),
        Some(&None),
        "恢复后清掉通知"
    );

    // 停止同步并清空服务端：触发器没了、密钥删了、设置关了；本机数据留着
    a.call(Request::Stop { wipe_server: true });
    assert_eq!(a.view().state, "off");
    assert!(a.secrets.is_empty());
    assert!(!a.host.settings.lock().unwrap().enabled);
    for conn in [a.hist(), Connection::open(&a.cfg.spext_db).unwrap()] {
        assert_eq!(triggers(&conn), 0);
    }
    assert_eq!(a.texts(), vec!["A 的"]);
    // B 这边空间被清空了
    let Reply::View(v) = b.handle.call(Request::SyncNow).unwrap() else {
        panic!()
    };
    assert_eq!(v.state, "stopped");
}
