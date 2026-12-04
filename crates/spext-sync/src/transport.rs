//! 和服务端说话：先拼成与 HTTP 库无关的请求（[`RawRequest`]），再交给 [`RawClient`] 发出去。
//! 应用里用 [`UreqClient`]；测试里可以换成直接调服务端逻辑、会丢包的假网络。

use crate::protocol::*;
use base64::Engine as _;
use serde::de::DeserializeOwned;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
#[cfg(feature = "ureq")]
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawRequest {
    pub method: &'static str,
    /// 路径和查询串，例如 `/v1/spaces/<id>/pull?after=3&limit=500`
    pub path: String,
    pub headers: Vec<(String, String)>,
    pub body: Option<Vec<u8>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawResponse {
    pub status: u16,
    /// `Retry-After`（秒）
    pub retry_after: Option<u64>,
    pub body: Vec<u8>,
}

/// 发一个请求。`Err` 是网络层失败（连不上、超时、读到一半断了），这时服务端可能处理了也可能没有。
pub trait RawClient: Send + Sync {
    fn send(&self, base: &str, req: &RawRequest) -> Result<RawResponse, String>;
}

/// 服务器地址检查的结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerUrl {
    /// 主机名（IPv6 带方括号），给界面显示「要连到哪里」
    pub host: String,
    /// `https://`
    pub secure: bool,
    /// 主机是本机回环地址（`localhost`、`127.x.x.x`、`[::1]`）
    pub loopback: bool,
}

/// 检查服务器的基础地址（协议 §2.2）：只收 `https://主机[:端口][/路径]`；`http://` 只在主机是回环地址，
/// 或者 `allow_insecure_http`（给在局域网自部署、明确知道风险的用户的开关，默认关）时收。
/// 不收用户名密码（`user@`）、查询串、片段、反斜杠、空白和控制字符。
pub fn check_server(url: &str, allow_insecure_http: bool) -> Result<ServerUrl, String> {
    if url
        .bytes()
        .any(|b| b.is_ascii_whitespace() || b.is_ascii_control() || b >= 0x80)
        || url.contains(['?', '#', '\\', '@'])
    {
        return Err("server address has characters that are not allowed".into());
    }
    let (scheme, rest) = url
        .split_once("://")
        .ok_or("server address must start with https://")?;
    let secure = match scheme.to_ascii_lowercase().as_str() {
        "https" => true,
        "http" => false,
        _ => return Err("server address must start with https://".into()),
    };
    let authority = rest.split('/').next().unwrap_or("");
    let (host, port) = if let Some(v6) = authority.strip_prefix('[') {
        let (h, after) = v6.split_once(']').ok_or("bad IPv6 address")?;
        h.parse::<std::net::Ipv6Addr>()
            .map_err(|_| "bad IPv6 address")?;
        let port = match after {
            "" => None,
            p => Some(p.strip_prefix(':').ok_or("bad port")?),
        };
        (format!("[{h}]"), port)
    } else {
        match authority.rsplit_once(':') {
            Some((h, p)) => (h.to_string(), Some(p)),
            None => (authority.to_string(), None),
        }
    };
    if host.is_empty() || host == "[]" {
        return Err("server address has no host".into());
    }
    if let Some(p) = port {
        if p.is_empty()
            || !p.bytes().all(|b| b.is_ascii_digit())
            || !(1..=65535).contains(&p.parse::<u32>().unwrap_or(0))
        {
            return Err("bad port in server address".into());
        }
    }
    let bare = host.trim_start_matches('[').trim_end_matches(']');
    let loopback = host.eq_ignore_ascii_case("localhost")
        || bare
            .parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.is_loopback());
    if !secure && !loopback && !allow_insecure_http {
        return Err(
            "plain http:// is only allowed for this computer (127.0.0.1); use https://".into(),
        );
    }
    Ok(ServerUrl {
        host: host.to_ascii_lowercase(),
        secure,
        loopback,
    })
}

#[cfg(feature = "ureq")]
/// 用 ureq 发请求。只走 HTTPS（回环地址和显式打开的「不安全」开关例外），不跟重定向。
pub struct UreqClient {
    agent: ureq::Agent,
    allow_insecure_http: bool,
}

/// 一次请求最多读多少字节的响应（别的 [`RawClient`] 实现也照这个上限）。
pub const MAX_RESPONSE: u64 = 64 * 1024 * 1024;

#[cfg(feature = "ureq")]
impl UreqClient {
    pub fn new(timeout: Duration) -> Self {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(timeout))
            .http_status_as_error(false)
            // 不跟重定向：被劫持的或者恶意的服务端不能把带凭证的请求引到别的地址（或者从 https 降到 http）
            .max_redirects(0)
            .user_agent(concat!("spext-sync/", env!("CARGO_PKG_VERSION")))
            .build()
            .into();
        Self {
            agent,
            allow_insecure_http: false,
        }
    }

    /// 允许对非回环地址用 `http://`（局域网自部署、用户明确打开「不安全的连接」时）。默认关。
    pub fn allow_insecure_http(mut self, allow: bool) -> Self {
        self.allow_insecure_http = allow;
        self
    }
}

#[cfg(feature = "ureq")]
impl Default for UreqClient {
    fn default() -> Self {
        Self::new(Duration::from_secs(60))
    }
}

#[cfg(feature = "ureq")]
impl RawClient for UreqClient {
    fn send(&self, base: &str, req: &RawRequest) -> Result<RawResponse, String> {
        let base = base.trim_end_matches('/');
        check_server(base, self.allow_insecure_http)?;
        let url = format!("{base}{}", req.path);
        let result = match (req.method, &req.body) {
            ("GET", _) => {
                let mut r = self.agent.get(&url);
                for (k, v) in &req.headers {
                    r = r.header(k.as_str(), v.as_str());
                }
                r.call()
            }
            ("DELETE", _) => {
                let mut r = self.agent.delete(&url);
                for (k, v) in &req.headers {
                    r = r.header(k.as_str(), v.as_str());
                }
                r.call()
            }
            (m, body) => {
                let mut r = match m {
                    "PUT" => self.agent.put(&url),
                    _ => self.agent.post(&url),
                };
                for (k, v) in &req.headers {
                    r = r.header(k.as_str(), v.as_str());
                }
                r.header("Content-Type", "application/json")
                    .send(body.as_deref().unwrap_or(&[]))
            }
        };
        let mut resp = result.map_err(|e| e.to_string())?;
        let status = resp.status().as_u16();
        let retry_after = resp
            .headers()
            .get("retry-after")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.trim().parse().ok());
        let body = resp
            .body_mut()
            .with_config()
            .limit(MAX_RESPONSE)
            .read_to_vec()
            .map_err(|e| e.to_string())?;
        Ok(RawResponse {
            status,
            retry_after,
            body,
        })
    }
}

/// 请求失败。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApiError {
    /// 网络层失败（服务端可能处理了也可能没有）
    Network(String),
    /// 服务端回了错误
    Status {
        status: u16,
        code: String,
        message: String,
        retry_after: Option<u64>,
    },
    /// 响应看不懂
    Decode(String),
}

impl ApiError {
    /// 等一会儿重试可能就好了：网络、限流、服务端 5xx（507 除外：配额满、服务端满了，要人处理，协议 §5.9）。
    pub fn is_transient(&self) -> bool {
        match self {
            ApiError::Network(_) => true,
            ApiError::Status { status, .. } => *status == 429 || (*status >= 500 && *status != 507),
            ApiError::Decode(_) => false,
        }
    }

    pub fn code(&self) -> Option<&str> {
        match self {
            ApiError::Status { code, .. } => Some(code),
            _ => None,
        }
    }

    pub fn retry_after(&self) -> Option<u64> {
        match self {
            ApiError::Status { retry_after, .. } => *retry_after,
            _ => None,
        }
    }
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ApiError::Network(e) => write!(f, "network error: {e}"),
            ApiError::Status {
                status,
                code,
                message,
                ..
            } => write!(f, "server returned {status} {code}: {message}"),
            ApiError::Decode(e) => write!(f, "unexpected response: {e}"),
        }
    }
}

impl std::error::Error for ApiError {}

/// 流量统计（请求体 + 响应体字节数，不含 HTTP 头）。
#[derive(Debug, Default)]
pub struct Traffic {
    pub up: AtomicU64,
    pub down: AtomicU64,
    pub requests: AtomicU64,
}

/// 一个同步空间的接口。
pub struct Api {
    pub base: String,
    raw: Arc<dyn RawClient>,
    space: String,
    auth: String,
    device: String,
    invite: Option<String>,
    pub traffic: Arc<Traffic>,
}

pub fn b64(data: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(data)
}

pub fn unb64(s: &str) -> Option<Vec<u8>> {
    base64::engine::general_purpose::STANDARD.decode(s).ok()
}

impl Api {
    pub fn new(base: &str, raw: Arc<dyn RawClient>, space: &str, auth: &str, device: &str) -> Self {
        Self {
            base: base.trim_end_matches('/').to_string(),
            raw,
            space: space.into(),
            auth: auth.into(),
            device: device.into(),
            invite: None,
            traffic: Arc::new(Traffic::default()),
        }
    }

    pub fn with_invite(mut self, invite: Option<String>) -> Self {
        self.invite = invite;
        self
    }

    pub fn device(&self) -> &str {
        &self.device
    }

    fn headers(&self) -> Vec<(String, String)> {
        let mut h = vec![
            ("Authorization".into(), format!("Bearer {}", self.auth)),
            (HEADER_DEVICE.into(), self.device.clone()),
        ];
        if let Some(i) = &self.invite {
            h.push((HEADER_INVITE.into(), i.clone()));
        }
        h
    }

    fn space_path(&self, rest: &str) -> String {
        format!("{API_PREFIX}/spaces/{}{rest}", self.space)
    }

    pub fn call<T: DeserializeOwned>(&self, req: RawRequest) -> Result<T, ApiError> {
        self.traffic.requests.fetch_add(1, Ordering::Relaxed);
        self.traffic.up.fetch_add(
            req.body.as_ref().map_or(0, |b| b.len() as u64),
            Ordering::Relaxed,
        );
        let resp = self.raw.send(&self.base, &req).map_err(ApiError::Network)?;
        self.traffic
            .down
            .fetch_add(resp.body.len() as u64, Ordering::Relaxed);
        if !(200..300).contains(&resp.status) {
            let body: Option<ErrorBody> = serde_json::from_slice(&resp.body).ok();
            return Err(ApiError::Status {
                status: resp.status,
                code: body
                    .as_ref()
                    .map(|b| b.error.clone())
                    .unwrap_or_else(|| format!("http_{}", resp.status)),
                message: body.map(|b| b.message).unwrap_or_default(),
                retry_after: resp.retry_after,
            });
        }
        serde_json::from_slice(&resp.body).map_err(|e| ApiError::Decode(e.to_string()))
    }

    pub fn info(&self) -> Result<Info, ApiError> {
        self.call(RawRequest {
            method: "GET",
            path: format!("{API_PREFIX}/info"),
            headers: vec![],
            body: None,
        })
    }

    /// 注册本设备（同步空间不存在时新建）。
    pub fn register(&self, info_blob: &[u8]) -> Result<DevicesResponse, ApiError> {
        let body = serde_json::to_vec(&RegisterRequest {
            info: b64(info_blob),
        })
        .expect("serialize");
        self.call(RawRequest {
            method: "PUT",
            path: self.space_path(&format!("/devices/{}", self.device)),
            headers: self.headers(),
            body: Some(body),
        })
    }

    pub fn devices(&self) -> Result<DevicesResponse, ApiError> {
        self.call(RawRequest {
            method: "GET",
            path: self.space_path("/devices"),
            headers: self.headers(),
            body: None,
        })
    }

    pub fn revoke(&self, device: &str) -> Result<DevicesResponse, ApiError> {
        self.call(RawRequest {
            method: "DELETE",
            path: self.space_path(&format!("/devices/{device}")),
            headers: self.headers(),
            body: None,
        })
    }

    pub fn status(&self) -> Result<SpaceStatus, ApiError> {
        self.call(RawRequest {
            method: "GET",
            path: self.space_path(""),
            headers: self.headers(),
            body: None,
        })
    }

    /// 清空并关闭同步空间。之后用这把密钥的请求都会收到 `space_closed`。
    pub fn delete_space(&self) -> Result<serde_json::Value, ApiError> {
        self.call(RawRequest {
            method: "DELETE",
            path: self.space_path(""),
            headers: self.headers(),
            body: None,
        })
    }

    pub fn push(&self, records: Vec<PushRecord>) -> Result<PushResponse, ApiError> {
        let body = serde_json::to_vec(&PushRequest { records }).expect("serialize");
        self.call(RawRequest {
            method: "POST",
            path: self.space_path("/push"),
            headers: self.headers(),
            body: Some(body),
        })
    }

    pub fn pull(&self, after: u64, limit: u32) -> Result<PullResponse, ApiError> {
        self.call(RawRequest {
            method: "GET",
            path: self.space_path(&format!("/pull?after={after}&limit={limit}")),
            headers: self.headers(),
            body: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(feature = "ureq")]
    use std::io::{Read, Write};
    #[cfg(feature = "ureq")]
    use std::net::TcpListener;

    #[test]
    fn server_addresses_must_be_https_except_loopback() {
        for ok in [
            "https://sync.example.com",
            "https://sync.example.com:8443/spext",
            "HTTPS://Sync.Example.com/",
            "https://[2001:db8::1]:443",
            "http://127.0.0.1:8787",
            "http://localhost",
            "http://[::1]:1",
        ] {
            assert!(check_server(ok, false).is_ok(), "{ok}");
        }
        for bad in [
            "http://sync.example.com",
            "http://192.168.1.5:8787",
            "ftp://sync.example.com",
            "file:///etc/passwd",
            "sync.example.com",
            "https://",
            "https://:443",
            "https://user:pw@sync.example.com",
            "https://evil.com\\@good.com",
            "https://sync.example.com/?x=1",
            "https://sync.example.com/#x",
            "https://sync.example.com:0",
            "https://sync.example.com:99999",
            "https://sync.example.com:12a",
            "https://sync.exa mple.com",
            "https://[::1",
            "https://[nothex]:1",
            "javascript:alert(1)",
        ] {
            assert!(check_server(bad, false).is_err(), "{bad}");
        }
        // 「不安全」开关只放开 http，别的照样拒
        assert!(check_server("http://192.168.1.5:8787", true).is_ok());
        assert!(check_server("ftp://192.168.1.5", true).is_err());
        let s = check_server("https://Sync.Example.com:8443/x", false).unwrap();
        assert_eq!(
            (s.host.as_str(), s.secure, s.loopback),
            ("sync.example.com", true, false)
        );
    }

    #[test]
    fn quota_and_full_server_are_permanent() {
        let st = |status: u16, code: &str| ApiError::Status {
            status,
            code: code.into(),
            message: String::new(),
            retry_after: None,
        };
        assert!(!st(507, code::QUOTA_EXCEEDED).is_transient());
        assert!(!st(507, code::TOO_MANY_SPACES).is_transient());
        assert!(!st(507, "whatever").is_transient());
        assert!(st(503, code::SERVER_ERROR).is_transient());
        assert!(st(429, code::RATE_LIMITED).is_transient());
        assert!(!st(302, "http_302").is_transient());
    }

    #[cfg(feature = "ureq")]
    #[test]
    fn ureq_client_refuses_plain_http_to_other_hosts_without_connecting() {
        let c = UreqClient::new(Duration::from_secs(2));
        let req = RawRequest {
            method: "GET",
            path: "/v1/info".into(),
            headers: vec![],
            body: None,
        };
        // 192.0.2.0/24 是文档用的地址，不会有人回应；被拒是在连接之前
        let err = c.send("http://192.0.2.1:9", &req).unwrap_err();
        assert!(err.contains("https"), "{err}");
    }

    /// 起一个只回一次固定响应的本机 HTTP 服务（127.0.0.1、随机端口），返回地址和「有没有人连过」。
    #[cfg(feature = "ureq")]
    fn one_shot(response: &'static str) -> (String, std::thread::JoinHandle<bool>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        l.set_nonblocking(true).unwrap();
        let addr = format!("http://{}", l.local_addr().unwrap());
        let h = std::thread::spawn(move || {
            let deadline = std::time::Instant::now() + Duration::from_secs(3);
            while std::time::Instant::now() < deadline {
                if let Ok((mut s, _)) = l.accept() {
                    s.set_nonblocking(false).unwrap();
                    s.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
                    let mut buf = [0u8; 4096];
                    let _ = s.read(&mut buf);
                    let _ = s.write_all(response.as_bytes());
                    return true;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            false
        });
        (addr, h)
    }

    #[cfg(feature = "ureq")]
    #[test]
    fn ureq_client_does_not_follow_redirects() {
        let (target, target_hit) = one_shot("HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}");
        let redirect: &'static str = Box::leak(
            format!(
                "HTTP/1.1 307 Temporary Redirect\r\nLocation: {target}/v1/info\r\nContent-Length: 0\r\n\r\n"
            )
            .into_boxed_str(),
        );
        let (origin, origin_hit) = one_shot(redirect);
        let api = Api::new(
            &origin,
            Arc::new(UreqClient::new(Duration::from_secs(2))),
            &"0".repeat(32),
            "token",
            &"0".repeat(32),
        );
        let err = api.status().unwrap_err();
        assert!(
            matches!(err, ApiError::Status { status: 307, .. }),
            "{err:?}"
        );
        assert!(!err.is_transient());
        assert!(origin_hit.join().unwrap());
        assert!(!target_hit.join().unwrap(), "followed the redirect");
    }
}
