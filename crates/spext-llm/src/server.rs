//! 启动、等待、结束一个 llama-server。
//!
//! 每次启动：选一个空闲端口、生成一个随机 API 密钥，只监听 `127.0.0.1`，关掉网页界面和
//! `/slots`（`/slots` 会列出缓存里的提示词，也就是用户口述的内容）。这样本机别的程序、
//! 浏览器里的网页就算猜到端口，也没法用它、也看不到内容。
//!
//! 推理参数和工作包 4 评测 Qwen3.5-4B 时一样：温度 0、上下文 4096、一个并发槽、全部层放 GPU，
//! 关掉思考（Qwen3.5 不关会先想几十秒）。

use crate::guard::GUARD_FLAG;
use crate::http;
use std::collections::hash_map::RandomState;
use std::fmt;
use std::fs::File;
use std::hash::{BuildHasher, Hasher};
use std::io::{BufRead, BufReader};
use std::net::{Ipv4Addr, TcpListener};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::time::{Duration, Instant};

/// 上下文长度。校正的系统提示词约 700 个 token，一句话几十个，4096 足够；和评测时一样。
pub const DEFAULT_CTX: u32 = 4096;

#[derive(Debug, Clone)]
pub struct ServerOptions {
    /// llama-server 可执行文件。
    pub server_exe: PathBuf,
    /// GGUF 模型文件。
    pub model_path: PathBuf,
    /// 请求里 `model` 字段对应的名字（llama-server 只认这一个模型，写什么都行）。
    pub alias: String,
    /// 把模型放 GPU（`-ngl 99`）；`false` 时完全不用 GPU（`--device none -ngl 0`）。
    pub gpu: bool,
    pub ctx_size: u32,
    /// 推理线程数；`None` 由 llama.cpp 自己定。
    pub threads: Option<u32>,
    /// llama-server 的输出写到这里（每次启动清空）；`None` 不留。
    pub log_path: Option<PathBuf>,
    /// 守护程序：`Some(exe)` 时以 `exe --spext-llm-guard …` 启动，应用退出时 llama-server
    /// 跟着退出（见 [`crate::guard`]）。`None` 直接启动（测试用）。
    pub guard_exe: Option<PathBuf>,
    /// 等模型加载完的最长时间。
    pub ready_timeout: Duration,
    /// 不传给 llama-server 的环境变量（Handy 给自己的 Metal 设的 `GGML_METAL_NO_RESIDENCY` 等）。
    pub env_remove: Vec<String>,
    /// 追加的参数（联想补全的续写进程用，见 [`completion_args`]）。
    pub extra_args: Vec<String>,
}

impl ServerOptions {
    pub fn new(server_exe: impl Into<PathBuf>, model_path: impl Into<PathBuf>) -> Self {
        Self {
            server_exe: server_exe.into(),
            model_path: model_path.into(),
            alias: "local".into(),
            gpu: true,
            ctx_size: DEFAULT_CTX,
            threads: None,
            log_path: None,
            guard_exe: None,
            ready_timeout: Duration::from_secs(90),
            env_remove: Vec::new(),
            extra_args: Vec::new(),
        }
    }

    /// 联想补全的续写进程（M3）：上下文 2048、上下文检查点 8 个、间隔 16 token（见 [`completion_args`]）。
    pub fn for_completion(server_exe: impl Into<PathBuf>, model_path: impl Into<PathBuf>) -> Self {
        let mut o = Self::new(server_exe, model_path);
        o.ctx_size = COMPLETION_CTX;
        o.extra_args = completion_args();
        o
    }
}

/// 续写进程的上下文长度：窗口最多几百字（约 300～500 token），加个人化提示约 150 token、续写 24 token。
pub const COMPLETION_CTX: u32 = 2048;

/// 续写进程额外的参数。
///
/// Qwen3.5 有线性注意力层（循环状态），退格时不能截断缓存，要从上下文检查点恢复。llama-server 默认每个槽
/// 最多 32 个检查点、列表满了时清掉间隔小于 8192 token 的。实测（docs/m3.md「前缀缓存」）：每个检查点
/// 19.3 MiB，32 个让进程多占约 600 MB；8 个、间隔 16 时只多 160 MB，退格 2～40 个字都只重算 4～11 个 token。
pub fn completion_args() -> Vec<String> {
    ["--ctx-checkpoints", "8", "--checkpoint-min-step", "16"]
        .map(String::from)
        .to_vec()
}

/// 拼 llama-server 的参数（不含可执行文件本身）。
pub fn server_args(opts: &ServerOptions, port: u16, api_key: &str) -> Vec<String> {
    let mut args: Vec<String> = vec![
        "--model".into(),
        opts.model_path.to_string_lossy().into_owned(),
        "--alias".into(),
        opts.alias.clone(),
        "--host".into(),
        "127.0.0.1".into(),
        "--port".into(),
        port.to_string(),
        "--api-key".into(),
        api_key.into(),
        "--ctx-size".into(),
        opts.ctx_size.to_string(),
        "--parallel".into(),
        "1".into(),
        "--temp".into(),
        "0".into(),
        // 关掉思考：模板参数 enable_thinking=false，等同请求里的 reasoning_effort: "none"。
        // Handy 自己的后处理流程不会给这个服务商传 reasoning_effort，所以在服务端关。
        "--chat-template-kwargs".into(),
        r#"{"enable_thinking":false}"#.into(),
        "--no-webui".into(),
        "--no-slots".into(),
        "--offline".into(),
        // 不在内存里另存旧提示的缓存（默认最多 8 GB）。实测评测集通过率、延迟不变（docs/m1.md 工作包 7）
        "--cache-ram".into(),
        "0".into(),
    ];
    if opts.gpu {
        args.extend(["--n-gpu-layers".into(), "99".into()]);
    } else {
        args.extend([
            "--device".into(),
            "none".into(),
            "--n-gpu-layers".into(),
            "0".into(),
        ]);
    }
    if let Some(t) = opts.threads {
        args.extend(["--threads".into(), t.to_string()]);
    }
    args.extend(opts.extra_args.iter().cloned());
    args
}

#[derive(Debug)]
pub enum StartError {
    /// 这个构建没带 llama-server。
    MissingServer(PathBuf),
    /// 模型文件不在。
    MissingModel(PathBuf),
    Spawn(std::io::Error),
    /// 进程在模型加载完之前退出了（崩溃、模型坏了、端口被占……），附退出码。
    Exited(Option<i32>),
    Timeout,
}

impl fmt::Display for StartError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StartError::MissingServer(p) => write!(f, "llama-server not found at {}", p.display()),
            StartError::MissingModel(p) => write!(f, "model not found at {}", p.display()),
            StartError::Spawn(e) => write!(f, "failed to start llama-server: {e}"),
            StartError::Exited(code) => {
                write!(f, "llama-server exited while loading (code {code:?})")
            }
            StartError::Timeout => write!(f, "llama-server did not become ready in time"),
        }
    }
}

impl std::error::Error for StartError {}

/// 一个正在跑的 llama-server（经守护启动时，`child` 是守护进程）。
pub struct LlamaServer {
    child: Child,
    /// 守护的 stdin，关掉它守护就结束 llama-server。
    guard_stdin: Option<ChildStdin>,
    server_pid: u32,
    port: u16,
    api_key: String,
    gpu: bool,
    model_path: PathBuf,
    started: Instant,
}

/// 选一个空闲端口（绑定 0 端口再放开）。
pub fn free_port() -> std::io::Result<u16> {
    Ok(TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?
        .local_addr()?
        .port())
}

/// 本次启动的 API 密钥：128 位，来自标准库每个哈希器的随机种子（系统随机数）。
pub fn random_key() -> String {
    let mut out = String::with_capacity(32);
    for i in 0..2u64 {
        let mut h = RandomState::new().build_hasher();
        h.write_u64(i);
        h.write_u128(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or_default(),
        );
        h.write_u32(std::process::id());
        out.push_str(&format!("{:016x}", h.finish()));
    }
    out
}

impl LlamaServer {
    /// 启动并等到模型加载完（`/health` 返回 200）。会阻塞，最长 `ready_timeout`。
    pub fn start(opts: &ServerOptions) -> Result<Self, StartError> {
        if !opts.server_exe.is_file() {
            return Err(StartError::MissingServer(opts.server_exe.clone()));
        }
        if !opts.model_path.is_file() {
            return Err(StartError::MissingModel(opts.model_path.clone()));
        }
        let port = free_port().map_err(StartError::Spawn)?;
        let api_key = random_key();
        let args = server_args(opts, port, &api_key);

        let log = opts
            .log_path
            .as_ref()
            .and_then(|p| File::create(p).ok().map(|_| p.clone()));

        let mut cmd = match &opts.guard_exe {
            Some(guard) => {
                let mut c = Command::new(guard);
                c.arg(GUARD_FLAG)
                    .arg(log.as_deref().map(Path::as_os_str).unwrap_or("-".as_ref()))
                    .arg(&opts.server_exe)
                    .args(&args)
                    .stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .stderr(log_stdio(log.as_deref()));
                c
            }
            None => {
                let mut c = Command::new(&opts.server_exe);
                c.args(&args)
                    .stdin(Stdio::null())
                    .stdout(log_stdio(log.as_deref()))
                    .stderr(log_stdio(log.as_deref()));
                c
            }
        };
        for key in &opts.env_remove {
            cmd.env_remove(key);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }

        let mut child = cmd.spawn().map_err(StartError::Spawn)?;
        let (guard_stdin, server_pid) = if opts.guard_exe.is_some() {
            // 守护启动 llama-server 后先写一行进程号；守护起不来时读到结束
            let mut line = String::new();
            if let Some(out) = child.stdout.take() {
                let _ = BufReader::new(out).read_line(&mut line);
            }
            match line.trim().parse::<u32>() {
                Ok(pid) => (child.stdin.take(), pid),
                Err(_) => {
                    let code = child.wait().ok().and_then(|s| s.code());
                    return Err(StartError::Exited(code));
                }
            }
        } else {
            (None, child.id())
        };

        let mut server = LlamaServer {
            child,
            guard_stdin,
            server_pid,
            port,
            api_key,
            gpu: opts.gpu,
            model_path: opts.model_path.clone(),
            started: Instant::now(),
        };
        let deadline = Instant::now() + opts.ready_timeout;
        loop {
            if let Ok(Some(status)) = server.child.try_wait() {
                return Err(StartError::Exited(status.code()));
            }
            if http::health(port) == Some(200) {
                log::info!(
                    "llama-server ready on port {port} in {:?} (pid {}, gpu {})",
                    server.started.elapsed(),
                    server.server_pid,
                    server.gpu
                );
                return Ok(server);
            }
            if Instant::now() >= deadline {
                server.shutdown();
                return Err(StartError::Timeout);
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// OpenAI 兼容接口的地址（`…/v1`）。
    pub fn base_url(&self) -> String {
        format!("http://127.0.0.1:{}/v1", self.port)
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn api_key(&self) -> &str {
        &self.api_key
    }

    /// llama-server 本身的进程号（经守护启动时不是 [`Self::child_pid`]）。
    pub fn server_pid(&self) -> u32 {
        self.server_pid
    }

    /// 直接启动的子进程（守护或 llama-server）的进程号。
    pub fn child_pid(&self) -> u32 {
        self.child.id()
    }

    pub fn gpu(&self) -> bool {
        self.gpu
    }

    pub fn model_path(&self) -> &Path {
        &self.model_path
    }

    /// 进程还在不在（崩溃、被结束了返回 `false`）。
    pub fn is_running(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    /// 结束 llama-server：经守护的先关管道让守护去结束它，等不到再直接结束守护。
    pub fn stop(mut self) {
        self.shutdown();
    }

    fn shutdown(&mut self) {
        if !self.is_running() {
            return;
        }
        if self.guard_stdin.take().is_some() {
            let deadline = Instant::now() + Duration::from_secs(3);
            while Instant::now() < deadline {
                if !self.is_running() {
                    return;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            log::warn!("llama-server guard did not exit after its pipe closed; killing it");
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for LlamaServer {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn log_stdio(log: Option<&Path>) -> Stdio {
    log.and_then(|p| std::fs::OpenOptions::new().append(true).open(p).ok())
        .map(Stdio::from)
        .unwrap_or_else(Stdio::null)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn args_match_the_evaluated_setup() {
        let opts = ServerOptions::new("/x/llama-server", "/m/q.gguf");
        let args = server_args(&opts, 4321, "k");
        let joined = args.join(" ");
        for want in [
            "--model /m/q.gguf",
            "--host 127.0.0.1",
            "--port 4321",
            "--api-key k",
            "--ctx-size 4096",
            "--parallel 1",
            "--temp 0",
            r#"--chat-template-kwargs {"enable_thinking":false}"#,
            "--no-webui",
            "--no-slots",
            "--offline",
            "--cache-ram 0",
            "--n-gpu-layers 99",
        ] {
            assert!(joined.contains(want), "missing {want} in {joined}");
        }
        assert!(!joined.contains("--device"));
    }

    #[test]
    fn cpu_only_keeps_everything_off_the_gpu() {
        let mut opts = ServerOptions::new("/x/llama-server", "/m/q.gguf");
        opts.gpu = false;
        opts.threads = Some(4);
        let joined = server_args(&opts, 1, "k").join(" ");
        assert!(joined.contains("--device none --n-gpu-layers 0"));
        assert!(joined.contains("--threads 4"));
    }

    #[test]
    fn completion_servers_keep_few_checkpoints() {
        let opts = ServerOptions::for_completion("/x/llama-server", "/m/base.gguf");
        let joined = server_args(&opts, 1, "k").join(" ");
        assert!(joined.contains("--ctx-size 2048"));
        assert!(joined.contains("--ctx-checkpoints 8 --checkpoint-min-step 16"));
        assert!(joined.contains("--parallel 1"));
    }

    #[test]
    fn keys_are_long_and_differ() {
        let (a, b) = (random_key(), random_key());
        assert_eq!(a.len(), 32);
        assert!(a.chars().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(a, b);
    }

    #[test]
    fn missing_files_are_reported_before_spawning() {
        let opts = ServerOptions::new("/definitely/not/here", "/nor/this.gguf");
        assert!(matches!(
            LlamaServer::start(&opts),
            Err(StartError::MissingServer(_))
        ));
        let exe = std::env::current_exe().unwrap();
        let opts = ServerOptions::new(&exe, "/nor/this.gguf");
        assert!(matches!(
            LlamaServer::start(&opts),
            Err(StartError::MissingModel(_))
        ));
    }
}
