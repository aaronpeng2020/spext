//! HTTP 层：hyper，HTTP/1.1。读请求头、请求体都有超时和大小上限，处理放到阻塞线程池（SQLite 是同步的）。

use crate::service::{Request, Response, Service};
use bytes::Bytes;
use http_body_util::{BodyExt, Full, Limited};
use hyper::body::Incoming;
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper_util::rt::{TokioIo, TokioTimer};
use spext_sync::protocol::{code, ErrorBody};
use std::collections::HashMap;
use std::convert::Infallible;
use std::future::Future;
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;
use tokio::net::TcpListener;

#[derive(Debug, Clone)]
pub struct HttpOptions {
    /// 在反向代理后面：用 `X-Forwarded-For` 最右边的地址当客户端 IP（只有一层代理、并且服务端只让代理连时才打开）
    pub trust_proxy: bool,
    pub header_timeout: Duration,
    pub body_timeout: Duration,
}

impl Default for HttpOptions {
    fn default() -> Self {
        Self {
            trust_proxy: false,
            header_timeout: Duration::from_secs(10),
            body_timeout: Duration::from_secs(60),
        }
    }
}

fn error(status: u16, code: &str, msg: &str) -> hyper::Response<Full<Bytes>> {
    to_hyper(Response {
        status,
        retry_after: None,
        body: serde_json::to_vec(&ErrorBody {
            error: code.into(),
            message: msg.into(),
        })
        .unwrap_or_default(),
    })
}

fn to_hyper(r: Response) -> hyper::Response<Full<Bytes>> {
    let mut b = hyper::Response::builder()
        .status(r.status)
        .header("Content-Type", "application/json")
        .header("Cache-Control", "no-store");
    if let Some(s) = r.retry_after {
        b = b.header("Retry-After", s.to_string());
    }
    b.body(Full::new(Bytes::from(r.body)))
        .unwrap_or_else(|_| hyper::Response::new(Full::new(Bytes::new())))
}

async fn handle(
    req: hyper::Request<Incoming>,
    svc: Arc<Service>,
    peer: IpAddr,
    opts: Arc<HttpOptions>,
) -> Result<hyper::Response<Full<Bytes>>, Infallible> {
    let max = svc.config.limits.max_body_bytes;
    let declared = req
        .headers()
        .get(hyper::header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<u64>().ok());
    if declared.is_some_and(|n| n > max) {
        return Ok(error(
            413,
            code::PAYLOAD_TOO_LARGE,
            "request body too large",
        ));
    }
    let ip = if opts.trust_proxy {
        req.headers()
            .get("x-forwarded-for")
            .and_then(|v| v.to_str().ok())
            // 最右边的是我们自己的代理加上的；左边的客户端可以随便填
            .and_then(|v| v.rsplit(',').next())
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or(peer)
    } else {
        peer
    };
    let method = req.method().as_str().to_string();
    let path = req.uri().path().to_string();
    let query = req.uri().query().unwrap_or("").to_string();
    let headers: HashMap<String, String> = req
        .headers()
        .iter()
        .filter_map(|(k, v)| {
            Some((
                k.as_str().to_ascii_lowercase(),
                v.to_str().ok()?.to_string(),
            ))
        })
        .collect();
    let body = Limited::new(req.into_body(), max as usize);
    let body = match tokio::time::timeout(opts.body_timeout, body.collect()).await {
        Err(_) => return Ok(error(408, code::BAD_REQUEST, "request body timed out")),
        Ok(Err(_)) => {
            return Ok(error(
                413,
                code::PAYLOAD_TOO_LARGE,
                "request body too large",
            ))
        }
        Ok(Ok(c)) => c.to_bytes().to_vec(),
    };
    let r = Request {
        method,
        path,
        query,
        headers,
        body,
        ip,
    };
    let resp = tokio::task::spawn_blocking(move || svc.handle(&r)).await;
    Ok(match resp {
        Ok(r) => to_hyper(r),
        Err(_) => error(500, code::SERVER_ERROR, "handler panicked"),
    })
}

/// 在 `listener` 上服务，直到 `shutdown` 完成。
pub async fn serve(
    listener: TcpListener,
    svc: Arc<Service>,
    opts: HttpOptions,
    shutdown: impl Future<Output = ()>,
) -> std::io::Result<()> {
    let opts = Arc::new(opts);
    tokio::pin!(shutdown);
    loop {
        tokio::select! {
            accepted = listener.accept() => {
                let (stream, peer): (_, SocketAddr) = match accepted {
                    Ok(a) => a,
                    Err(e) => {
                        eprintln!("accept failed: {e}");
                        tokio::time::sleep(Duration::from_millis(100)).await;
                        continue;
                    }
                };
                let svc = svc.clone();
                let opts = opts.clone();
                tokio::spawn(async move {
                    let header_timeout = opts.header_timeout;
                    let service = service_fn(move |req| handle(req, svc.clone(), peer.ip(), opts.clone()));
                    let conn = http1::Builder::new()
                        .timer(TokioTimer::new())
                        .header_read_timeout(header_timeout)
                        .max_buf_size(64 * 1024)
                        .serve_connection(TokioIo::new(stream), service);
                    // 一条连接最多活 10 分钟
                    let _ = tokio::time::timeout(Duration::from_secs(600), conn).await;
                });
            }
            _ = &mut shutdown => return Ok(()),
        }
    }
}
