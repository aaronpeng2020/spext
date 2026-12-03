//! 测试用的守护程序，和应用里 `<SPEXT> --spext-llm-guard …` 是同一段代码。
//!
//! - `spext-llm-guard --spext-llm-guard <日志|-> <llama-server> <参数…>`：守护。
//! - `spext-llm-guard --hold <llama-server> <参数…>`：扮演「应用」：以守护方式启动 llama-server，
//!   把 llama-server 的进程号写到 stdout，然后一直等着。测试直接把它杀掉，看 llama-server 会不会跟着退出。

use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

fn main() {
    if spext_llm::is_guard_invocation() {
        std::process::exit(spext_llm::run_guard());
    }
    let args: Vec<_> = std::env::args_os().collect();
    if args.get(1).is_some_and(|a| a == "--hold") && args.len() >= 3 {
        // 故意不 wait：这个进程会一直等到被测试杀掉
        #[allow(clippy::zombie_processes)]
        let mut guard = Command::new(std::env::current_exe().expect("current exe"))
            .arg(spext_llm::GUARD_FLAG)
            .arg("-")
            .args(&args[2..])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("spawn guard");
        let mut line = String::new();
        BufReader::new(guard.stdout.take().expect("stdout"))
            .read_line(&mut line)
            .expect("server pid");
        let mut out = std::io::stdout().lock();
        let _ = out.write_all(line.as_bytes());
        let _ = out.flush();
        let _stdin = guard.stdin.take();
        loop {
            std::thread::sleep(std::time::Duration::from_secs(3600));
        }
    }
    eprintln!(
        "usage: spext-llm-guard {} <log|-> <llama-server> [args…] | --hold <llama-server> [args…]",
        spext_llm::GUARD_FLAG
    );
    std::process::exit(2);
}
