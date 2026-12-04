//! 限流：每个同步空间每分钟的请求数；每个 IP 十分钟内认证失败的次数。都在内存里（重启清零），固定窗口。

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Mutex;

const MINUTE: i64 = 60_000;
const AUTH_WINDOW: i64 = 10 * MINUTE;
/// 表太大时清掉过期的窗口
const PRUNE_AT: usize = 10_000;

#[derive(Default)]
pub struct Limiter {
    spaces: Mutex<HashMap<String, (i64, u32)>>,
    ips: Mutex<HashMap<IpAddr, (i64, u32, bool)>>,
}

fn secs_until(end: i64, now: i64) -> u64 {
    ((end - now).max(0) as u64).div_ceil(1000).max(1)
}

impl Limiter {
    /// 记一次请求；超了返回要等几秒。
    pub fn space_request(&self, space: &str, now: i64, per_minute: u32) -> Option<u64> {
        let mut m = self.spaces.lock().ok()?;
        if m.len() > PRUNE_AT {
            m.retain(|_, (start, _)| now - *start < MINUTE);
        }
        let e = m.entry(space.to_string()).or_insert((now, 0));
        if now - e.0 >= MINUTE {
            *e = (now, 0);
        }
        if e.1 >= per_minute {
            return Some(secs_until(e.0 + MINUTE, now));
        }
        e.1 += 1;
        None
    }

    /// 记一次认证失败。
    pub fn auth_failed(&self, ip: IpAddr, now: i64, limit: u32) {
        let Ok(mut m) = self.ips.lock() else { return };
        if m.len() > PRUNE_AT {
            m.retain(|_, (start, _, _)| now - *start < AUTH_WINDOW);
        }
        let e = m.entry(ip).or_insert((now, 0, false));
        if now - e.0 >= AUTH_WINDOW {
            *e = (now, 0, false);
        }
        e.1 += 1;
        if e.1 >= limit {
            e.2 = true;
        }
    }

    /// 这个 IP 现在被封着吗（返回要等几秒）。
    pub fn ip_blocked(&self, ip: IpAddr, now: i64) -> Option<u64> {
        let m = self.ips.lock().ok()?;
        let (start, _, blocked) = m.get(&ip)?;
        (*blocked && now - start < AUTH_WINDOW).then(|| secs_until(start + AUTH_WINDOW, now))
    }
}
