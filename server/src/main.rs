//! `spext-sync-server`：SPEXT 同步协议的参考服务端。用法见 `--help` 和 server/README.md。

use spext_sync_server::http::{serve, HttpOptions};
use spext_sync_server::policy::check_registration;
use spext_sync_server::service::{system_clock, Config, Service};
use spext_sync_server::store::Store;
use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;

const HELP: &str = "spext-sync-server — SPEXT 同步服务（只存密文）

用法：spext-sync-server [选项]

  --listen <地址:端口>   监听地址（默认 127.0.0.1:8787；环境变量 SPEXT_SYNC_LISTEN）
  --db <路径>            SQLite 数据库文件（默认 ./spext-sync.db；SPEXT_SYNC_DB）
  --invite <邀请码>      设了以后，新建同步空间要带这个邀请码（SPEXT_SYNC_INVITE）
  --open-registration    不设邀请码又对外监听（不是 127.0.0.1）时必须加这个才启动：任何人都能建同步空间
                         （SPEXT_SYNC_OPEN_REGISTRATION=1）
  --trust-proxy          在反向代理后面：用 X-Forwarded-For 最右边的地址当客户端 IP（SPEXT_SYNC_TRUST_PROXY=1）
  --max-spaces <N>       最多多少个同步空间（默认 1000）
  --quota-mb <N>         每个同步空间的存储上限，MB（默认 512）
  --rate <N>             每个同步空间每分钟最多几个请求（默认 600）
  --max-devices <N>      每个同步空间最多几台设备，不算已撤销的（默认 32）
  --spaces-per-hour <N>  每个 IP 每小时最多新建几个同步空间（默认 10）
  --max-connections <N>  同时最多几条连接（默认 512）
  --help                 显示这段说明

不带 TLS：放到 HTTPS 反向代理（Caddy、nginx）后面用，见 server/README.md。";

fn main() {
    let mut args = std::env::args().skip(1);
    let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    let mut listen = env("SPEXT_SYNC_LISTEN").unwrap_or_else(|| "127.0.0.1:8787".into());
    let mut db = PathBuf::from(env("SPEXT_SYNC_DB").unwrap_or_else(|| "spext-sync.db".into()));
    let mut config = Config {
        invite: env("SPEXT_SYNC_INVITE"),
        ..Config::default()
    };
    let mut http = HttpOptions {
        trust_proxy: env("SPEXT_SYNC_TRUST_PROXY").is_some_and(|v| v == "1" || v == "true"),
        ..HttpOptions::default()
    };
    let mut open_registration =
        env("SPEXT_SYNC_OPEN_REGISTRATION").is_some_and(|v| v == "1" || v == "true");
    let num = |v: Option<String>, name: &str| -> u64 {
        v.and_then(|v| v.parse().ok()).unwrap_or_else(|| {
            eprintln!("{name} needs a number");
            std::process::exit(2)
        })
    };
    while let Some(a) = args.next() {
        match a.as_str() {
            "--listen" => listen = args.next().unwrap_or_default(),
            "--db" => db = PathBuf::from(args.next().unwrap_or_default()),
            "--invite" => config.invite = args.next().filter(|v| !v.is_empty()),
            "--trust-proxy" => http.trust_proxy = true,
            "--open-registration" => open_registration = true,
            "--spaces-per-hour" => {
                config.spaces_per_ip_per_hour = num(args.next(), "--spaces-per-hour") as u32
            }
            "--max-connections" => {
                http.max_connections = num(args.next(), "--max-connections") as usize
            }
            "--max-spaces" => config.max_spaces = num(args.next(), "--max-spaces"),
            "--quota-mb" => config.limits.quota_bytes = num(args.next(), "--quota-mb") << 20,
            "--rate" => config.limits.rate_per_minute = num(args.next(), "--rate") as u32,
            "--max-devices" => config.limits.max_devices = num(args.next(), "--max-devices") as u32,
            "--help" | "-h" => {
                println!("{HELP}");
                return;
            }
            other => {
                eprintln!("unknown option {other}\n\n{HELP}");
                std::process::exit(2);
            }
        }
    }
    match check_registration(&listen, config.invite.is_some(), open_registration) {
        Ok(Some(warning)) => eprintln!("{warning}"),
        Ok(None) => {}
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(2);
        }
    }
    let store = match Store::open(&db) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("cannot open database {}: {e}", db.display());
            std::process::exit(1);
        }
    };
    let svc = Arc::new(Service::new(store, config, system_clock()));
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("tokio runtime");
    rt.block_on(async move {
        let listener = match tokio::net::TcpListener::bind(&listen).await {
            Ok(l) => l,
            Err(e) => {
                eprintln!("cannot listen on {listen}: {e}");
                std::process::exit(1);
            }
        };
        let addr = listener.local_addr().expect("local addr");
        // 第一行固定格式，测试和脚本靠它拿到实际端口
        println!("spext-sync-server listening on http://{addr}");
        let _ = std::io::stdout().flush();
        let shutdown = async {
            #[cfg(unix)]
            {
                let mut term =
                    tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
                        .expect("signal handler");
                tokio::select! {
                    _ = tokio::signal::ctrl_c() => {},
                    _ = term.recv() => {},
                }
            }
            #[cfg(not(unix))]
            {
                let _ = tokio::signal::ctrl_c().await;
            }
        };
        if let Err(e) = serve(listener, svc, http, shutdown).await {
            eprintln!("server error: {e}");
            std::process::exit(1);
        }
        eprintln!("spext-sync-server stopped");
    });
}
