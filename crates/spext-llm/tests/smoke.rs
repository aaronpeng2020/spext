//! 真起 llama-server 的冒烟测试（CI 在 macOS 和 Windows 上用一个很小的模型、纯 CPU 跑）。
//!
//! 需要两个环境变量，没设就跳过（普通的 `cargo test` 不受影响）：
//!
//! - `SPEXT_LLAMA_SERVER`：llama-server 可执行文件（`build-llama-server.sh` 的产物）
//! - `SPEXT_LLM_TEST_MODEL`：GGUF 模型（CI 用 ggml-org/models 的 tinyllamas/stories260K.gguf，1.2 MB）
//!
//! `SPEXT_LLM_TEST_GPU=1` 时放 GPU（默认纯 CPU）。

use spext_llm::server::{LlamaServer, ServerOptions, StartError};
use spext_llm::{http, GUARD_FLAG};
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

fn env_path(key: &str) -> Option<PathBuf> {
    std::env::var_os(key)
        .map(PathBuf::from)
        .filter(|p| p.is_file())
}

fn setup() -> Option<(PathBuf, PathBuf)> {
    match (
        env_path("SPEXT_LLAMA_SERVER"),
        env_path("SPEXT_LLM_TEST_MODEL"),
    ) {
        (Some(s), Some(m)) => Some((s, m)),
        _ => {
            eprintln!("skipped: set SPEXT_LLAMA_SERVER and SPEXT_LLM_TEST_MODEL to run");
            None
        }
    }
}

fn options(server: &PathBuf, model: &PathBuf) -> ServerOptions {
    let mut o = ServerOptions::new(server, model);
    o.gpu = std::env::var("SPEXT_LLM_TEST_GPU").as_deref() == Ok("1");
    o.ctx_size = 512;
    o.threads = Some(2);
    o.ready_timeout = Duration::from_secs(60);
    o
}

fn guard_exe() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_spext-llm-guard"))
}

#[cfg(unix)]
fn alive(pid: u32) -> bool {
    // SAFETY: 信号 0 只检查进程是否存在。
    unsafe { libc::kill(pid as libc::pid_t, 0) == 0 }
}

#[cfg(windows)]
fn alive(pid: u32) -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, STILL_ACTIVE};
    use windows_sys::Win32::System::Threading::{
        GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    // SAFETY: 只查询退出码，句柄用完就关。
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return false;
        }
        let mut code = 0u32;
        let ok = GetExitCodeProcess(h, &mut code);
        CloseHandle(h);
        ok != 0 && code == STILL_ACTIVE as u32
    }
}

fn wait_gone(pid: u32, within: Duration) -> bool {
    let deadline = Instant::now() + within;
    while Instant::now() < deadline {
        if !alive(pid) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    !alive(pid)
}

fn chat(server: &LlamaServer, key: Option<&str>) -> http::Response {
    let body = serde_json::json!({
        "model": "local",
        "messages": [
            {"role": "system", "content": "Repeat the text."},
            {"role": "user", "content": "<transcript>Once upon a time</transcript>"}
        ],
        "max_tokens": 16
    });
    http::request(
        server.port(),
        "POST",
        "/v1/chat/completions",
        key,
        Some(&body.to_string()),
        Duration::from_secs(60),
    )
    .expect("chat request")
}

#[test]
fn smoke_chat_completion_on_cpu() {
    let Some((server_exe, model)) = setup() else {
        return;
    };
    let t0 = Instant::now();
    let server = LlamaServer::start(&options(&server_exe, &model)).expect("start");
    eprintln!("ready in {:?}", t0.elapsed());
    assert!(server.base_url().starts_with("http://127.0.0.1:"));

    let r = chat(&server, Some(server.api_key()));
    assert_eq!(r.status, 200, "{}", r.body);
    let v: serde_json::Value = serde_json::from_str(&r.body).expect("json");
    let content = v["choices"][0]["message"]["content"]
        .as_str()
        .expect("content");
    eprintln!("reply: {content:?}");

    // 没有密钥、错的密钥都拒绝；口述内容不能从 /slots 读出来
    assert_eq!(chat(&server, None).status, 401);
    assert_eq!(chat(&server, Some("wrong")).status, 401);
    let slots = http::request(
        server.port(),
        "GET",
        "/slots",
        Some(server.api_key()),
        None,
        Duration::from_secs(5),
    )
    .unwrap();
    assert_ne!(slots.status, 200, "/slots must be disabled: {}", slots.body);

    let (pid, port) = (server.server_pid(), server.port());
    server.stop();
    assert!(
        wait_gone(pid, Duration::from_secs(5)),
        "server still running"
    );
    assert_eq!(http::health(port), None);
}

#[test]
fn guard_ends_the_server_when_the_pipe_closes() {
    let Some((server_exe, model)) = setup() else {
        return;
    };
    let mut o = options(&server_exe, &model);
    o.guard_exe = Some(guard_exe());
    let server = LlamaServer::start(&o).expect("start through guard");
    let (server_pid, guard_pid) = (server.server_pid(), server.child_pid());
    assert_ne!(server_pid, guard_pid);
    assert!(alive(server_pid));
    let r = chat(&server, Some(server.api_key()));
    assert_eq!(r.status, 200);
    server.stop();
    assert!(
        wait_gone(server_pid, Duration::from_secs(5)),
        "server outlived its guard"
    );
    assert!(
        wait_gone(guard_pid, Duration::from_secs(5)),
        "guard still running"
    );
}

/// 模拟应用被强制结束：一个「应用」进程（测试程序的 `--hold` 模式）拿着守护的 stdin，
/// 直接把它杀掉，llama-server 必须跟着退出。
#[test]
fn server_follows_a_killed_app() {
    let Some((server_exe, model)) = setup() else {
        return;
    };
    let o = options(&server_exe, &model);
    let port = spext_llm::server::free_port().unwrap();
    let args = spext_llm::server::server_args(&o, port, "k");
    let mut app = Command::new(guard_exe())
        .arg("--hold")
        .arg(&server_exe)
        .args(&args)
        .stdout(Stdio::piped())
        .spawn()
        .expect("spawn holder");
    let mut line = String::new();
    BufReader::new(app.stdout.take().unwrap())
        .read_line(&mut line)
        .unwrap();
    let server_pid: u32 = line.trim().parse().expect("server pid");
    let deadline = Instant::now() + Duration::from_secs(60);
    while http::health(port) != Some(200) {
        assert!(Instant::now() < deadline, "server never became ready");
        std::thread::sleep(Duration::from_millis(50));
    }
    app.kill().unwrap(); // SIGKILL / TerminateProcess：「应用」来不及做任何清理
    let _ = app.wait();
    assert!(
        wait_gone(server_pid, Duration::from_secs(5)),
        "server outlived the killed app"
    );
}

#[test]
fn a_crashed_server_is_noticed() {
    let Some((server_exe, model)) = setup() else {
        return;
    };
    let mut server = LlamaServer::start(&options(&server_exe, &model)).expect("start");
    assert!(server.is_running());
    let pid = server.server_pid();
    kill(pid);
    let deadline = Instant::now() + Duration::from_secs(5);
    while server.is_running() {
        assert!(Instant::now() < deadline, "crash not noticed");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn a_broken_model_fails_to_start() {
    let Some((server_exe, _)) = setup() else {
        return;
    };
    let dir = std::env::temp_dir().join(format!("spext-llm-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let bad = dir.join("broken.gguf");
    std::fs::write(&bad, b"GGUF this is not a model").unwrap();
    let r = LlamaServer::start(&options(&server_exe, &bad));
    let _ = std::fs::remove_dir_all(&dir);
    assert!(matches!(r, Err(StartError::Exited(_))), "got {:?}", r.err());
}

#[test]
fn guard_without_arguments_fails() {
    let out = Command::new(guard_exe()).arg(GUARD_FLAG).output().unwrap();
    assert_eq!(out.status.code(), Some(2));
}

#[cfg(unix)]
fn kill(pid: u32) {
    // SAFETY: 结束测试自己启动的进程。
    unsafe {
        libc::kill(pid as libc::pid_t, libc::SIGKILL);
    }
}

#[cfg(windows)]
fn kill(pid: u32) {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{OpenProcess, TerminateProcess, PROCESS_TERMINATE};
    // SAFETY: 结束测试自己启动的进程。
    unsafe {
        let h = OpenProcess(PROCESS_TERMINATE, 0, pid);
        if !h.is_null() {
            TerminateProcess(h, 1);
            CloseHandle(h);
        }
    }
}

/// 联想补全（M3）：续写进程的参数、流式请求、前缀缓存、取消之后服务照常接下一个请求、`Managed` 按需启动和结束。
#[test]
fn completion_streams_caches_and_cancels() {
    use spext_llm::completion::{complete, Cancel, Error, Request, Stop};
    use spext_llm::managed::Managed;
    let Some((server, model)) = setup() else {
        return;
    };
    let mut opts = options(&server, &model);
    opts.extra_args = spext_llm::server::completion_args();
    // 和应用一样经守护启动：续写进程也不留孤儿
    opts.guard_exe = Some(guard_exe());
    let managed = Managed::new();
    let ep = managed.ensure(opts.clone()).expect("start");
    assert!(managed.running());
    // 同一个模型再要一次：还是那个进程
    assert_eq!(managed.ensure(opts.clone()).unwrap(), ep);

    let t = Duration::from_secs(30);
    let prompt = "Once upon a time, there was a little girl named Lily. She loved to play";
    let req = |p: &'static str, n: u32| Request {
        prompt: p,
        n_predict: n,
        grammar: None,
    };
    // 预热，再接着打几个字：只算新的部分
    complete(
        ep.port,
        &ep.api_key,
        &req(prompt, 1),
        t,
        &Cancel::new(),
        |_| true,
    )
    .unwrap();
    let longer = "Once upon a time, there was a little girl named Lily. She loved to play outside";
    let out = complete(
        ep.port,
        &ep.api_key,
        &req(longer, 8),
        t,
        &Cancel::new(),
        |_| true,
    )
    .unwrap();
    assert!(!out.pieces.is_empty());
    assert!(out.pieces.iter().all(|p| p.1.is_some()), "logprobs");
    let timings = out.timings.expect("timings");
    assert!(timings.cache_n > 0, "{timings:?}");
    assert!(timings.prompt_n < 10, "{timings:?}");

    // 提前收手
    let out = complete(
        ep.port,
        &ep.api_key,
        &req(prompt, 50),
        t,
        &Cancel::new(),
        |s| s.len() < 3,
    )
    .unwrap();
    assert_eq!(out.stop, Some(Stop::Early));

    // 别的线程取消：立刻返回，服务马上能接下一个请求
    let cancel = Cancel::new();
    let c2 = cancel.clone();
    let (port, key) = (ep.port, ep.api_key.clone());
    let h = std::thread::spawn(move || complete(port, &key, &req(prompt, 400), t, &c2, |_| true));
    std::thread::sleep(Duration::from_millis(30));
    cancel.cancel();
    let r = h.join().unwrap();
    assert!(
        matches!(r, Err(Error::Cancelled)) || r.is_ok(),
        "{:?}",
        r.err()
    );
    let started = Instant::now();
    complete(
        ep.port,
        &ep.api_key,
        &req(longer, 4),
        t,
        &Cancel::new(),
        |_| true,
    )
    .unwrap();
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "{:?}",
        started.elapsed()
    );

    let pid = ep.server_pid;
    managed.stop("test");
    assert!(wait_gone(pid, Duration::from_secs(5)));
    assert!(!managed.running());
}
