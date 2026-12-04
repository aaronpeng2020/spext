//! 集成测试共用：参考服务端进程（`server/`，只听 127.0.0.1 随机端口）、代替 Swift URLSession 的 HTTP 传输。
#![allow(dead_code)]

use spext_ffi::sync::{HttpRequest, HttpResponse, HttpTransport, TransportError};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

/// 服务端可执行文件：`SPEXT_SYNC_SERVER_BIN` 指定，没指定就编一次 `server/`（只编一次）。
pub fn server_bin() -> &'static Path {
    static BIN: OnceLock<PathBuf> = OnceLock::new();
    BIN.get_or_init(|| {
        if let Ok(p) = std::env::var("SPEXT_SYNC_SERVER_BIN") {
            return PathBuf::from(p);
        }
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../server");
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
        target.join("debug").join("spext-sync-server")
    })
}

pub struct Server {
    child: Child,
    pub url: String,
    _dir: tempfile::TempDir,
}

impl Server {
    pub fn start() -> Self {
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

/// 代替 Swift 的 `URLSessionTransport`：不跟重定向，HTTP 错误码原样返回。
pub struct UreqTransport(ureq::Agent);

impl Default for UreqTransport {
    fn default() -> Self {
        UreqTransport(
            ureq::Agent::config_builder()
                .timeout_global(Some(Duration::from_secs(30)))
                .http_status_as_error(false)
                .max_redirects(0)
                .build()
                .into(),
        )
    }
}

impl HttpTransport for UreqTransport {
    fn send(&self, r: HttpRequest) -> Result<HttpResponse, TransportError> {
        let fail = |e: ureq::Error| TransportError::Failed {
            message: e.to_string(),
        };
        let mut resp = match (r.method.as_str(), r.body) {
            ("GET", _) => {
                let mut b = self.0.get(&r.url);
                for h in &r.headers {
                    b = b.header(h.name.as_str(), h.value.as_str());
                }
                b.call().map_err(fail)?
            }
            ("DELETE", _) => {
                let mut b = self.0.delete(&r.url);
                for h in &r.headers {
                    b = b.header(h.name.as_str(), h.value.as_str());
                }
                b.call().map_err(fail)?
            }
            (m, body) => {
                let mut b = if m == "PUT" {
                    self.0.put(&r.url)
                } else {
                    self.0.post(&r.url)
                };
                for h in &r.headers {
                    b = b.header(h.name.as_str(), h.value.as_str());
                }
                b.header("Content-Type", "application/json")
                    .send(body.unwrap_or_default())
                    .map_err(fail)?
            }
        };
        let status = resp.status().as_u16();
        let retry_after_secs = resp
            .headers()
            .get("retry-after")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.trim().parse().ok());
        let body = resp.body_mut().read_to_vec().map_err(fail)?;
        Ok(HttpResponse {
            status,
            retry_after_secs,
            body,
        })
    }
}
