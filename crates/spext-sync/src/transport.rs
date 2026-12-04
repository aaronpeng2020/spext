//! 和服务端说话：先拼成与 HTTP 库无关的请求（[`RawRequest`]），再交给 [`RawClient`] 发出去。
//! 应用里用 [`UreqClient`]；测试里可以换成直接调服务端逻辑、会丢包的假网络。

use crate::protocol::{self, *};
use base64::Engine as _;
use serde::de::DeserializeOwned;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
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

/// 用 ureq 发请求。
pub struct UreqClient {
    agent: ureq::Agent,
}

/// 一次请求最多读多少字节的响应。
const MAX_RESPONSE: u64 = 64 * 1024 * 1024;

impl UreqClient {
    pub fn new(timeout: Duration) -> Self {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(timeout))
            .http_status_as_error(false)
            .user_agent(concat!("spext-sync/", env!("CARGO_PKG_VERSION")))
            .build()
            .into();
        Self { agent }
    }
}

impl Default for UreqClient {
    fn default() -> Self {
        Self::new(Duration::from_secs(60))
    }
}

impl RawClient for UreqClient {
    fn send(&self, base: &str, req: &RawRequest) -> Result<RawResponse, String> {
        let url = format!("{}{}", base.trim_end_matches('/'), req.path);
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
    /// 等一会儿重试可能就好了：网络、限流、服务端 5xx（配额满除外）。
    pub fn is_transient(&self) -> bool {
        match self {
            ApiError::Network(_) => true,
            ApiError::Status { status, code, .. } => {
                *status == 429 || (*status >= 500 && code != protocol::code::QUOTA_EXCEEDED)
            }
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
