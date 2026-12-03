//! 守护进程：保证 llama-server 不会在应用退出后留下来。
//!
//! Handy 的识别工作进程是「父进程的 stdin 一关就退出」，应用崩溃、被强制结束时也一样。
//! llama-server 不读 stdin，所以在中间加一层：应用把自己的可执行文件带 [`GUARD_FLAG`]
//! 再启动一次（`main` 最前面用 [`is_guard_invocation`] 判断，和 Handy 的 `--transcribe-worker`
//! 一样），守护启动 llama-server 后读自己的 stdin：
//!
//! - 读到结束（应用退出、崩溃、被 `kill -9`，或应用主动关掉管道）→ 结束 llama-server，自己退出；
//! - llama-server 自己退出（崩溃）→ 守护带着它的退出码退出，应用看到守护没了就知道服务没了；
//! - 守护收到 SIGTERM / SIGHUP / SIGINT（Unix）→ 同样先结束 llama-server；
//! - Windows 上 llama-server 还放进一个「句柄关闭即结束」的作业对象，守护就算被强制结束，
//!   系统也会结束 llama-server。
//!
//! 命令行：`<exe> --spext-llm-guard <日志文件或 -> <llama-server> <参数…>`。
//! 守护启动 llama-server 后先在 stdout 写一行它的进程号，之后不再写 stdout。

use std::io::{BufRead, Write};
use std::process::{Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

pub const GUARD_FLAG: &str = "--spext-llm-guard";

/// 这个进程是不是被当作守护启动的。
pub fn is_guard_invocation() -> bool {
    std::env::args_os().nth(1).is_some_and(|a| a == GUARD_FLAG)
}

static STOP_SIGNAL: AtomicBool = AtomicBool::new(false);

#[cfg(unix)]
extern "C" fn on_signal(_: libc::c_int) {
    STOP_SIGNAL.store(true, Ordering::SeqCst);
}

#[cfg(unix)]
fn install_signal_handlers() {
    for sig in [libc::SIGTERM, libc::SIGHUP, libc::SIGINT] {
        // SAFETY: 处理函数只写一个原子变量，是异步信号安全的。
        unsafe {
            libc::signal(sig, on_signal as *const () as libc::sighandler_t);
        }
    }
}

#[cfg(not(unix))]
fn install_signal_handlers() {}

fn exit_code(status: ExitStatus) -> i32 {
    if let Some(code) = status.code() {
        return code;
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(sig) = status.signal() {
            return 128 + sig;
        }
    }
    1
}

/// 守护的主体，返回退出码。
pub fn run_guard() -> i32 {
    let args: Vec<std::ffi::OsString> = std::env::args_os().skip(2).collect();
    let [log, server, server_args @ ..] = args.as_slice() else {
        eprintln!("spext-llm-guard: usage: {GUARD_FLAG} <log|-> <llama-server> [args…]");
        return 2;
    };
    install_signal_handlers();

    let (stdout, stderr) = if log == "-" {
        (Stdio::null(), Stdio::null())
    } else {
        match std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(log)
        {
            Ok(f) => match f.try_clone() {
                Ok(f2) => (Stdio::from(f), Stdio::from(f2)),
                Err(_) => (Stdio::null(), Stdio::null()),
            },
            Err(_) => (Stdio::null(), Stdio::null()),
        }
    };

    let mut cmd = Command::new(server);
    cmd.args(server_args)
        .stdin(Stdio::null())
        .stdout(stdout)
        .stderr(stderr);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            eprintln!(
                "spext-llm-guard: failed to start {}: {e}",
                server.to_string_lossy()
            );
            return 127;
        }
    };
    #[cfg(windows)]
    let _job = job::kill_on_close(&child);

    {
        let mut out = std::io::stdout().lock();
        let _ = writeln!(out, "{}", child.id());
        let _ = out.flush();
    }

    // 应用那头的 stdin 断开 = 应用没了（或要求关闭）
    let parent_gone = Arc::new(AtomicBool::new(false));
    {
        let flag = parent_gone.clone();
        std::thread::spawn(move || {
            let stdin = std::io::stdin();
            let mut line = String::new();
            let mut lock = stdin.lock();
            loop {
                line.clear();
                match lock.read_line(&mut line) {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {}
                }
            }
            flag.store(true, Ordering::SeqCst);
        });
    }

    loop {
        match child.try_wait() {
            Ok(Some(status)) => return exit_code(status),
            Ok(None) => {}
            Err(_) => return 1,
        }
        if parent_gone.load(Ordering::SeqCst) || STOP_SIGNAL.load(Ordering::SeqCst) {
            let _ = child.kill();
            let _ = child.wait();
            return 0;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[cfg(windows)]
mod job {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
        SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };

    /// 作业对象的句柄在守护进程里，守护（不管怎么）退出时句柄关闭，系统结束 llama-server。
    pub struct Job(HANDLE);

    impl Drop for Job {
        fn drop(&mut self) {
            // SAFETY: 句柄是 CreateJobObjectW 返回的，只关一次。
            unsafe {
                CloseHandle(self.0);
            }
        }
    }

    pub fn kill_on_close(child: &std::process::Child) -> Option<Job> {
        // SAFETY: 按文档创建作业对象、设置限制、把子进程放进去；失败时只是少一层保护。
        unsafe {
            let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if job.is_null() {
                return None;
            }
            let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let ok = SetInformationJobObject(
                job,
                JobObjectExtendedLimitInformation,
                (&info as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            );
            if ok == 0 || AssignProcessToJobObject(job, child.as_raw_handle() as HANDLE) == 0 {
                CloseHandle(job);
                return None;
            }
            Some(Job(job))
        }
    }
}
