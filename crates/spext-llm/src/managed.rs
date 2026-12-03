//! 一个「按需启动」的 llama-server：要用时确保在跑（模型换了、进程没了就重启），GPU 上加载失败自动换
//! 纯 CPU，启动失败后退避（5 秒起翻倍），不会每次请求都去拉一个起不来的进程。
//!
//! 校正（`src-tauri/src/spext/local_llm.rs`）和联想补全（`autocomplete.rs`）各有一个，互不影响：
//! 两个进程、两份缓存，各自空闲卸载（理由见 docs/m3.md「和校正模型怎么共存」）。

use crate::server::{LlamaServer, ServerOptions, StartError};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, TryLockError};
use std::time::{Duration, Instant};

/// 在跑的服务的连接信息。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Endpoint {
    pub port: u16,
    pub api_key: String,
    pub gpu: bool,
    pub server_pid: u32,
}

impl Endpoint {
    /// OpenAI 兼容接口的地址（`…/v1`）。
    pub fn base_url(&self) -> String {
        format!("http://127.0.0.1:{}/v1", self.port)
    }

    fn of(s: &LlamaServer) -> Self {
        Self {
            port: s.port(),
            api_key: s.api_key().to_string(),
            gpu: s.gpu(),
            server_pid: s.server_pid(),
        }
    }
}

#[derive(Default)]
struct State {
    server: Option<LlamaServer>,
    /// GPU 上加载失败过，之后都用 CPU。
    cpu_only: bool,
    failures: u32,
    retry_after: Option<Instant>,
}

/// 见模块说明。
#[derive(Default)]
pub struct Managed {
    state: Mutex<State>,
}

/// 正在启动（另一个线程拿着锁）时 [`Managed::try_endpoint`] 返回它。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Busy {
    Starting,
}

impl Managed {
    pub fn new() -> Self {
        Self::default()
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// 确保 `opts.model_path` 在跑，返回连接信息。会阻塞到模型加载完（最长 `opts.ready_timeout`）。
    /// `opts.gpu` 是想不想用 GPU；之前 GPU 上失败过就直接用 CPU。
    pub fn ensure(&self, mut opts: ServerOptions) -> Result<Endpoint, String> {
        let mut st = self.lock();
        if let Some(server) = st.server.as_mut() {
            let same = server.model_path() == opts.model_path;
            if same && server.is_running() {
                return Ok(Endpoint::of(server));
            }
            if !server.is_running() {
                log::warn!(
                    "llama-server for {} exited unexpectedly; restarting it",
                    name(&opts.model_path)
                );
            }
        }
        if let Some(old) = st.server.take() {
            old.stop();
        }
        if let Some(t) = st.retry_after {
            if Instant::now() < t {
                return Err("llama-server failed to start recently".into());
            }
        }
        opts.gpu = opts.gpu && !st.cpu_only;
        let started = Instant::now();
        let result = match LlamaServer::start(&opts) {
            Err(e @ (StartError::Exited(_) | StartError::Timeout)) if opts.gpu => {
                log::warn!(
                    "llama-server failed to load {} on the GPU ({e}); retrying on the CPU",
                    name(&opts.model_path)
                );
                st.cpu_only = true;
                opts.gpu = false;
                LlamaServer::start(&opts)
            }
            r => r,
        };
        match result {
            Ok(server) => {
                log::info!(
                    "llama-server for {} ready in {:?} (gpu: {})",
                    name(&opts.model_path),
                    started.elapsed(),
                    server.gpu()
                );
                let ep = Endpoint::of(&server);
                st.server = Some(server);
                st.failures = 0;
                st.retry_after = None;
                Ok(ep)
            }
            Err(e) => {
                st.failures += 1;
                let wait = Duration::from_secs(5 * 2u64.pow(st.failures.min(6)));
                st.retry_after = Some(Instant::now() + wait);
                log::warn!(
                    "llama-server for {} failed to start: {e} (next try in {wait:?})",
                    name(&opts.model_path)
                );
                Err(e.to_string())
            }
        }
    }

    /// 不阻塞：在跑就返回连接信息；没在跑返回 `Ok(None)`；另一个线程正在启动返回 `Err(Busy)`。
    /// 进程已经退出的顺手清掉。
    pub fn try_endpoint(&self) -> Result<Option<Endpoint>, Busy> {
        let mut st = match self.state.try_lock() {
            Ok(g) => g,
            Err(TryLockError::Poisoned(e)) => e.into_inner(),
            Err(TryLockError::WouldBlock) => return Err(Busy::Starting),
        };
        let Some(server) = st.server.as_mut() else {
            return Ok(None);
        };
        if server.is_running() {
            return Ok(Some(Endpoint::of(server)));
        }
        log::warn!("llama-server exited unexpectedly");
        st.server = None;
        Ok(None)
    }

    /// 在跑的模型文件。
    pub fn model_path(&self) -> Option<PathBuf> {
        self.lock()
            .server
            .as_ref()
            .map(|s| s.model_path().to_path_buf())
    }

    /// 结束进程（会等正在进行的启动完成）。
    pub fn stop(&self, why: &str) {
        let mut st = self.lock();
        if let Some(server) = st.server.take() {
            log::info!(
                "Stopping llama-server for {} ({why})",
                name(server.model_path())
            );
            server.stop();
        }
    }

    pub fn running(&self) -> bool {
        self.lock().server.as_mut().is_some_and(|s| s.is_running())
    }

    /// 测试用：清掉启动失败的退避。
    pub fn reset_backoff(&self) {
        let mut st = self.lock();
        st.failures = 0;
        st.retry_after = None;
    }
}

fn name(p: &Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_files_fail_and_back_off() {
        let m = Managed::new();
        let opts = ServerOptions::new("/definitely/not/here", "/nor/this.gguf");
        assert!(m.ensure(opts.clone()).is_err());
        // 退避期内不再尝试
        let err = m.ensure(opts.clone()).unwrap_err();
        assert!(err.contains("recently"), "{err}");
        m.reset_backoff();
        assert!(!m.ensure(opts).unwrap_err().contains("recently"));
        assert_eq!(m.try_endpoint(), Ok(None));
        assert!(!m.running());
        assert!(m.model_path().is_none());
        m.stop("test");
    }
}
