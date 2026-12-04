//! 启动时的检查：开放注册（任何人都能新建同步空间）只在明确要求时才允许对外监听。

use std::net::{IpAddr, SocketAddr};

/// 监听地址是不是只在本机（回环地址；`localhost:端口` 也算）。解析不了的当作对外。
pub fn is_loopback_listen(listen: &str) -> bool {
    if let Ok(a) = listen.parse::<SocketAddr>() {
        return a.ip().is_loopback();
    }
    match listen.rsplit_once(':') {
        Some((host, _)) => {
            host.eq_ignore_ascii_case("localhost")
                || host
                    .trim_start_matches('[')
                    .trim_end_matches(']')
                    .parse::<IpAddr>()
                    .is_ok_and(|ip| ip.is_loopback())
        }
        None => false,
    }
}

/// 检查注册策略。返回要打印的警告，或者不允许启动的原因。
///
/// - 只在本机监听：随便（前面通常是 HTTPS 反向代理，由代理决定谁能连）。没设邀请码时提醒一句。
/// - 对外监听（例如 Docker 里的 `0.0.0.0`）又没设邀请码：任何人都能在你的服务器上建同步空间、占存储，
///   必须显式加 `--open-registration` 才启动，并打明显的警告。
pub fn check_registration(
    listen: &str,
    invite: bool,
    open_registration: bool,
) -> Result<Option<String>, String> {
    if invite {
        return Ok(None);
    }
    if is_loopback_listen(listen) {
        return Ok(Some(
            "note: no invite code set; anyone who can reach this server (e.g. through your reverse proxy) can create sync spaces"
                .into(),
        ));
    }
    if open_registration {
        return Ok(Some(format!(
            "WARNING: open registration on {listen}: anyone who can reach this server can create sync spaces and use its storage. Set --invite to restrict it."
        )));
    }
    Err(format!(
        "refusing to listen on {listen} without an invite code: anyone could create sync spaces. \
         Set --invite <code> (SPEXT_SYNC_INVITE), or pass --open-registration (SPEXT_SYNC_OPEN_REGISTRATION=1) if that is really what you want."
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_registration_needs_an_explicit_flag_when_listening_publicly() {
        for local in [
            "127.0.0.1:8787",
            "[::1]:8787",
            "localhost:8787",
            "127.0.0.1:0",
        ] {
            assert!(is_loopback_listen(local), "{local}");
            assert!(check_registration(local, false, false).is_ok());
        }
        for public in [
            "0.0.0.0:8787",
            "[::]:8787",
            "192.168.1.5:8787",
            "example.com:8787",
            "garbage",
        ] {
            assert!(!is_loopback_listen(public), "{public}");
            assert!(
                check_registration(public, false, false).is_err(),
                "{public}"
            );
            assert!(check_registration(public, true, false).unwrap().is_none());
            let w = check_registration(public, false, true).unwrap().unwrap();
            assert!(w.starts_with("WARNING"), "{w}");
        }
    }
}
