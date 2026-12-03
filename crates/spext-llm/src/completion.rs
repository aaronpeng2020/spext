//! 联想补全用的 `/completion` 客户端（M3 工作包 1）：流式、能被别的线程立刻取消、能提前收手。
//!
//! - **流式**：边生成边读，够用了（有一句话、或者字数够了）就关连接，不等模型写满 `n_predict`。
//! - **取消**：新的击键来了，别的线程调 [`Cancel::cancel`]，直接关掉 TCP 连接，读的一方立刻返回
//!   [`Error::Cancelled`]。llama-server 在写下一个片段时发现连接断了，停止生成、释放槽
//!   （还在算前文时要等前文算完才发现，前文进了缓存，下一次请求本来就要用）。
//! - **概率**：带 `n_probs: 1`，每个片段带上它的对数概率，算置信度用。
//!
//! 只用标准库和 serde_json，只连 `127.0.0.1`。

use serde_json::Value;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, Shutdown, SocketAddr, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// 一次续写请求。
#[derive(Debug, Clone)]
pub struct Request<'a> {
    pub prompt: &'a str,
    /// 最多生成几个 token（预热时 1：只要前文进缓存。llama-server 收到 0 也会生成 1 个）。
    pub n_predict: u32,
    /// GBNF 语法（用户打了一半的单词时约束续写的开头），`None` 不约束。
    pub grammar: Option<&'a str>,
}

impl Request<'_> {
    pub fn body(&self) -> String {
        let mut v = serde_json::json!({
            "prompt": self.prompt,
            "n_predict": self.n_predict,
            "temperature": 0.0,
            "top_k": 1,
            "stop": ["\n"],
            "cache_prompt": true,
            "n_probs": 1,
            "stream": true,
        });
        if let Some(g) = self.grammar {
            v["grammar"] = Value::String(g.to_string());
        }
        v.to_string()
    }
}

/// llama-server 报的耗时（最后一个事件里的 `timings`）。
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Timings {
    /// 这次实际算了多少个前文 token（缓存命中的不算）。
    pub prompt_n: i64,
    pub prompt_ms: f64,
    /// 从缓存里复用了多少个 token。
    pub cache_n: i64,
    pub predicted_n: i64,
    pub predicted_ms: f64,
}

/// 生成怎么停下的。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stop {
    /// 遇到换行或结束符：一句话自然写完了。
    Natural,
    /// 写满了 `n_predict`：最后一个词可能只出了一半。
    Limit,
    /// 调用方说够了，提前关了连接。
    Early,
}

#[derive(Debug, Clone, Default)]
pub struct Output {
    /// 片段和它的对数概率。
    pub pieces: Vec<(String, Option<f32>)>,
    pub stop: Option<Stop>,
    /// 提前收手时没有（服务端还没来得及发）。
    pub timings: Option<Timings>,
    /// 从发请求到收到第一个片段（毫秒）。
    pub first_piece_ms: Option<f64>,
}

impl Output {
    pub fn text(&self) -> String {
        self.pieces.iter().map(|p| p.0.as_str()).collect()
    }
}

#[derive(Debug)]
pub enum Error {
    Cancelled,
    Io(std::io::Error),
    Http(u16, String),
    Protocol(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Cancelled => write!(f, "cancelled"),
            Error::Io(e) => write!(f, "{e}"),
            Error::Http(code, body) => write!(f, "HTTP {code}: {body}"),
            Error::Protocol(m) => write!(f, "bad response: {m}"),
        }
    }
}

impl std::error::Error for Error {}

#[derive(Default)]
struct CancelInner {
    cancelled: AtomicBool,
    stream: Mutex<Option<TcpStream>>,
}

/// 取消一个进行中的请求（可以在别的线程里调）。克隆的句柄指向同一个请求。
#[derive(Clone, Default)]
pub struct Cancel(Arc<CancelInner>);

impl Cancel {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        self.0.cancelled.store(true, Ordering::SeqCst);
        if let Ok(mut s) = self.0.stream.lock() {
            if let Some(s) = s.take() {
                let _ = s.shutdown(Shutdown::Both);
            }
        }
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.cancelled.load(Ordering::SeqCst)
    }

    /// 两个句柄是不是同一个请求的。
    pub fn same(&self, other: &Cancel) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }

    fn attach(&self, s: &TcpStream) -> Result<(), Error> {
        let mut slot = self.0.stream.lock().map_err(|_| Error::Cancelled)?;
        if self.is_cancelled() {
            return Err(Error::Cancelled);
        }
        *slot = s.try_clone().ok();
        Ok(())
    }

    fn detach(&self) {
        if let Ok(mut s) = self.0.stream.lock() {
            *s = None;
        }
    }
}

/// 发一个续写请求，边读边交给 `keep_going(到目前为止的文字)`；它返回 `false` 就提前收手。
pub fn complete(
    port: u16,
    api_key: &str,
    req: &Request,
    timeout: Duration,
    cancel: &Cancel,
    mut keep_going: impl FnMut(&str) -> bool,
) -> Result<Output, Error> {
    if cancel.is_cancelled() {
        return Err(Error::Cancelled);
    }
    let started = Instant::now();
    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let mut stream = TcpStream::connect_timeout(&addr, timeout).map_err(Error::Io)?;
    // 读的时候每隔一小段醒一次看有没有被取消（Windows 上从别的线程 shutdown 打断不了阻塞的 read）
    stream.set_read_timeout(Some(POLL)).map_err(Error::Io)?;
    stream.set_write_timeout(Some(timeout)).map_err(Error::Io)?;
    let _ = stream.set_nodelay(true);
    cancel.attach(&stream)?;
    let polled = Polled {
        stream: stream.try_clone().map_err(Error::Io)?,
        cancel: cancel.clone(),
        idle: timeout,
    };
    let result = run(
        &mut stream,
        port,
        api_key,
        req,
        polled,
        started,
        &mut keep_going,
    );
    cancel.detach();
    let _ = stream.shutdown(Shutdown::Both);
    match result {
        Err(_) if cancel.is_cancelled() => Err(Error::Cancelled),
        r => r,
    }
}

fn run(
    stream: &mut TcpStream,
    port: u16,
    api_key: &str,
    req: &Request,
    polled: Polled,
    started: Instant,
    keep_going: &mut impl FnMut(&str) -> bool,
) -> Result<Output, Error> {
    let body = req.body();
    // 请求头和请求体一次写出
    let msg = format!(
        "POST /completion HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\
         Authorization: Bearer {api_key}\r\nContent-Type: application/json\r\n\
         Accept: text/event-stream\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(msg.as_bytes()).map_err(Error::Io)?;

    let cancel = polled.cancel.clone();
    let mut reader = BufReader::new(polled);
    let mut line = String::new();
    reader.read_line(&mut line).map_err(Error::Io)?;
    let status: u16 = line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| Error::Protocol(format!("status line {line:?}")))?;
    let mut chunked = false;
    loop {
        line.clear();
        if reader.read_line(&mut line).map_err(Error::Io)? == 0 {
            return Err(Error::Protocol("headers ended early".into()));
        }
        let l = line.trim_end();
        if l.is_empty() {
            break;
        }
        let lower = l.to_ascii_lowercase();
        if lower.starts_with("transfer-encoding:") && lower.contains("chunked") {
            chunked = true;
        }
    }
    let mut body = Body {
        reader,
        chunked,
        left: 0,
        done: false,
    };
    if status != 200 {
        let mut text = Vec::new();
        while let Some(chunk) = body.next_chunk().map_err(Error::Io)? {
            text.extend_from_slice(&chunk);
        }
        return Err(Error::Http(
            status,
            String::from_utf8_lossy(&text).into_owned(),
        ));
    }

    let mut out = Output::default();
    let mut text = String::new();
    let mut pending: Vec<u8> = Vec::new();
    while let Some(chunk) = body.next_chunk().map_err(Error::Io)? {
        if cancel.is_cancelled() {
            return Err(Error::Cancelled);
        }
        pending.extend_from_slice(&chunk);
        while let Some(nl) = pending.iter().position(|b| *b == b'\n') {
            let raw: Vec<u8> = pending.drain(..=nl).collect();
            let l = String::from_utf8_lossy(&raw);
            let Some(data) = l.trim().strip_prefix("data:") else {
                continue;
            };
            let v: Value = serde_json::from_str(data.trim())
                .map_err(|e| Error::Protocol(format!("{e}: {data}")))?;
            if let Some(err) = v.get("error") {
                return Err(Error::Protocol(err.to_string()));
            }
            let content = v.get("content").and_then(Value::as_str).unwrap_or("");
            if !content.is_empty() {
                let lp = v
                    .get("completion_probabilities")
                    .and_then(Value::as_array)
                    .and_then(|a| a.first())
                    .and_then(|p| p.get("logprob"))
                    .and_then(Value::as_f64)
                    .map(|x| x as f32);
                if out.first_piece_ms.is_none() {
                    out.first_piece_ms = Some(started.elapsed().as_secs_f64() * 1000.0);
                }
                out.pieces.push((content.to_string(), lp));
                text.push_str(content);
            }
            if v.get("stop").and_then(Value::as_bool) == Some(true) {
                out.timings = v.get("timings").map(parse_timings);
                out.stop = Some(match v.get("stop_type").and_then(Value::as_str) {
                    Some("limit") => Stop::Limit,
                    _ => Stop::Natural,
                });
                return Ok(out);
            }
            if !content.is_empty() && !keep_going(&text) {
                out.stop = Some(Stop::Early);
                return Ok(out);
            }
        }
    }
    Err(Error::Protocol("stream ended without a final event".into()))
}

fn parse_timings(v: &Value) -> Timings {
    let i = |k: &str| v.get(k).and_then(Value::as_i64).unwrap_or(0);
    let f = |k: &str| v.get(k).and_then(Value::as_f64).unwrap_or(0.0);
    Timings {
        prompt_n: i("prompt_n"),
        prompt_ms: f("prompt_ms"),
        cache_n: i("cache_n"),
        predicted_n: i("predicted_n"),
        predicted_ms: f("predicted_ms"),
    }
}

/// HTTP 正文：分块（chunked）或者读到连接关闭。
/// 读的时候多久醒一次看有没有被取消。
const POLL: Duration = Duration::from_millis(20);

/// 可取消的读：socket 的读超时设成 [`POLL`]，超时了就看一眼取消标记，没取消就接着读；
/// 连续 `idle` 没有数据才算超时。
struct Polled {
    stream: TcpStream,
    cancel: Cancel,
    idle: Duration,
}

impl Read for Polled {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let since = Instant::now();
        loop {
            match self.stream.read(buf) {
                Err(e)
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                    ) =>
                {
                    if self.cancel.is_cancelled() {
                        // 不能用 Interrupted：BufReader::read_line 遇到它会自动重试
                        return Err(std::io::Error::new(
                            std::io::ErrorKind::ConnectionAborted,
                            "cancelled",
                        ));
                    }
                    if since.elapsed() >= self.idle {
                        return Err(e);
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                r => return r,
            }
        }
    }
}

struct Body<R: BufRead> {
    reader: R,
    chunked: bool,
    left: usize,
    done: bool,
}

impl<R: BufRead> Body<R> {
    fn next_chunk(&mut self) -> std::io::Result<Option<Vec<u8>>> {
        if self.done {
            return Ok(None);
        }
        if !self.chunked {
            let mut buf = vec![0u8; 4096];
            let n = self.reader.read(&mut buf)?;
            if n == 0 {
                self.done = true;
                return Ok(None);
            }
            buf.truncate(n);
            return Ok(Some(buf));
        }
        if self.left == 0 {
            let mut size = String::new();
            loop {
                size.clear();
                if self.reader.read_line(&mut size)? == 0 {
                    self.done = true;
                    return Ok(None);
                }
                if !size.trim().is_empty() {
                    break;
                }
            }
            let n = usize::from_str_radix(size.trim().split(';').next().unwrap_or("0"), 16)
                .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
            if n == 0 {
                self.done = true;
                return Ok(None);
            }
            self.left = n;
        }
        let mut buf = vec![0u8; self.left.min(4096)];
        let n = self.reader.read(&mut buf)?;
        if n == 0 {
            self.done = true;
            return Ok(None);
        }
        buf.truncate(n);
        self.left -= n;
        if self.left == 0 {
            let mut crlf = String::new();
            self.reader.read_line(&mut crlf)?;
        }
        Ok(Some(buf))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    fn sse(events: &[&str]) -> String {
        let mut body = String::new();
        for e in events {
            let data = format!("data: {e}\n\n");
            body.push_str(&format!("{:x}\r\n{data}\r\n", data.len()));
        }
        body.push_str("0\r\n\r\n");
        format!("HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\n\r\n{body}")
    }

    /// 读完整个请求（请求头 + Content-Length 那么长的请求体）。
    fn read_request(s: &mut TcpStream) -> String {
        let mut got = Vec::new();
        let mut buf = [0u8; 4096];
        loop {
            let n = s.read(&mut buf).unwrap_or(0);
            if n == 0 {
                break;
            }
            got.extend_from_slice(&buf[..n]);
            let text = String::from_utf8_lossy(&got);
            if let Some(end) = text.find("\r\n\r\n") {
                let len = text[..end]
                    .lines()
                    .find_map(|l| {
                        l.to_ascii_lowercase()
                            .strip_prefix("content-length:")
                            .map(|v| v.trim().parse::<usize>().unwrap_or(0))
                    })
                    .unwrap_or(0);
                if got.len() >= end + 4 + len {
                    break;
                }
            }
        }
        String::from_utf8_lossy(&got).into_owned()
    }

    fn serve(response: String) -> (u16, std::thread::JoinHandle<String>) {
        let l = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = l.local_addr().unwrap().port();
        let h = std::thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            let req = read_request(&mut s);
            let _ = s.write_all(response.as_bytes());
            // 写完半关闭，再把对方剩下的读完：直接关掉时 Windows 会发 RST，客户端读不到已经发出的数据
            let _ = s.shutdown(Shutdown::Write);
            let mut rest = Vec::new();
            let _ = s.read_to_end(&mut rest);
            req
        });
        (port, h)
    }

    #[test]
    fn reads_pieces_probabilities_and_timings() {
        let (port, h) = serve(sse(&[
            r#"{"content":"审阅","stop":false,"completion_probabilities":[{"logprob":-0.5}]}"#,
            r#"{"content":"。","stop":false,"completion_probabilities":[{"logprob":-0.1}]}"#,
            r#"{"content":"","stop":true,"stop_type":"word","timings":{"prompt_n":4,"prompt_ms":7.5,"cache_n":690,"predicted_n":2,"predicted_ms":9.0}}"#,
        ]));
        let req = Request {
            prompt: "请您",
            n_predict: 24,
            grammar: Some("root ::= [^\\n]*"),
        };
        let out = complete(
            port,
            "k",
            &req,
            Duration::from_secs(5),
            &Cancel::new(),
            |_| true,
        )
        .unwrap();
        assert_eq!(out.text(), "审阅。");
        assert_eq!(out.pieces[0].1, Some(-0.5));
        assert_eq!(out.stop, Some(Stop::Natural));
        let t = out.timings.unwrap();
        assert_eq!((t.prompt_n, t.cache_n), (4, 690));
        let sent = h.join().unwrap();
        assert!(sent.starts_with("POST /completion HTTP/1.1\r\n"));
        assert!(sent.contains("Authorization: Bearer k\r\n"));
        assert!(sent.contains(r#""cache_prompt":true"#));
        assert!(sent.contains(r#""n_probs":1"#));
        assert!(sent.contains(r#""grammar":"root ::= [^\\n]*""#));
    }

    #[test]
    fn stops_early_when_told() {
        let (port, _h) = serve(sse(&[
            r#"{"content":"一","stop":false}"#,
            r#"{"content":"二","stop":false}"#,
            r#"{"content":"三","stop":false}"#,
        ]));
        let req = Request {
            prompt: "x",
            n_predict: 24,
            grammar: None,
        };
        let out = complete(
            port,
            "k",
            &req,
            Duration::from_secs(5),
            &Cancel::new(),
            |t| t.chars().count() < 2,
        )
        .unwrap();
        assert_eq!(out.text(), "一二");
        assert_eq!(out.stop, Some(Stop::Early));
        assert!(out.timings.is_none());
    }

    #[test]
    fn http_errors_and_limits() {
        let (port, _h) =
            serve("HTTP/1.1 401 Unauthorized\r\nContent-Length: 5\r\n\r\nnokey".to_string());
        let req = Request {
            prompt: "x",
            n_predict: 1,
            grammar: None,
        };
        match complete(
            port,
            "k",
            &req,
            Duration::from_secs(5),
            &Cancel::new(),
            |_| true,
        ) {
            Err(Error::Http(401, body)) => assert_eq!(body, "nokey"),
            other => panic!("{other:?}"),
        }
        let (port, _h) = serve(sse(&[
            r#"{"content":"半","stop":false}"#,
            r#"{"content":"","stop":true,"stop_type":"limit"}"#,
        ]));
        let out = complete(
            port,
            "k",
            &req,
            Duration::from_secs(5),
            &Cancel::new(),
            |_| true,
        )
        .unwrap();
        assert_eq!(out.stop, Some(Stop::Limit));
    }

    #[test]
    fn cancel_from_another_thread_returns_at_once() {
        // 服务端收到请求后什么都不发（模型还在算）
        let l = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = l.local_addr().unwrap().port();
        let _server = std::thread::spawn(move || {
            let (s, _) = l.accept().unwrap();
            std::thread::sleep(Duration::from_secs(5));
            drop(s);
        });
        let cancel = Cancel::new();
        let c2 = cancel.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(50));
            c2.cancel();
        });
        let req = Request {
            prompt: "x",
            n_predict: 24,
            grammar: None,
        };
        let t = Instant::now();
        let r = complete(port, "k", &req, Duration::from_secs(10), &cancel, |_| true);
        assert!(matches!(r, Err(Error::Cancelled)), "{r:?}");
        assert!(t.elapsed() < Duration::from_secs(1), "{:?}", t.elapsed());
        // 已经取消的句柄不再发请求
        assert!(matches!(
            complete(port, "k", &req, Duration::from_secs(1), &cancel, |_| true),
            Err(Error::Cancelled)
        ));
    }
}
