//! HTTP 层：连接数上限（只听 127.0.0.1 的随机端口，测试结束时关掉）。

use spext_sync_server::http::{serve, HttpOptions};
use spext_sync_server::service::{system_clock, Config, Service};
use spext_sync_server::store::Store;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::Arc;
use std::time::Duration;

fn healthz(s: &mut TcpStream) -> std::io::Result<String> {
    s.write_all(b"GET /healthz HTTP/1.1\r\nHost: x\r\n\r\n")?;
    let mut buf = [0u8; 512];
    let n = s.read(&mut buf)?;
    Ok(String::from_utf8_lossy(&buf[..n]).into_owned())
}

#[test]
fn connections_beyond_the_cap_are_closed() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let listener = rt
        .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
        .unwrap();
    let addr = listener.local_addr().unwrap();
    let svc = Arc::new(Service::new(
        Store::open_in_memory().unwrap(),
        Config::default(),
        system_clock(),
    ));
    let opts = HttpOptions {
        max_connections: 2,
        ..HttpOptions::default()
    };
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let server = rt.spawn(serve(listener, svc, opts, async {
        let _ = stopped.await;
    }));

    let connect = || {
        let s = TcpStream::connect(addr).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        s
    };
    // 两条连接占满（保持连接）
    let mut a = connect();
    let mut b = connect();
    assert!(healthz(&mut a).unwrap().starts_with("HTTP/1.1 200"));
    assert!(healthz(&mut b).unwrap().starts_with("HTTP/1.1 200"));
    // 第三条直接被关掉
    let mut c = connect();
    let r = healthz(&mut c);
    assert!(
        r.as_ref().map_or(true, |s| s.is_empty()),
        "third connection got {r:?}"
    );
    // 放掉一条以后又能连
    drop(a);
    let mut ok = false;
    for _ in 0..50 {
        std::thread::sleep(Duration::from_millis(20));
        if healthz(&mut connect()).is_ok_and(|s| s.starts_with("HTTP/1.1 200")) {
            ok = true;
            break;
        }
    }
    assert!(ok, "a slot was not released");
    drop(b);
    let _ = stop.send(());
    rt.block_on(server).unwrap().unwrap();
}
