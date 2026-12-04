//! 限流：每个同步空间每分钟的请求数；每个 IP 十分钟内认证失败的次数；每个 IP 每小时新建同步空间的个数。
//! 都在内存里（重启清零），固定窗口。
//!
//! 表的大小有上限：过期的窗口在表变大后清理（最多一窗口清一次，免得每个请求都持锁扫全表）；
//! 清完还是满的（大量不同的来源地址），新来的地址不再记——只是少挡几个，不会把内存吃光。
//! 凭证是 256 位随机数，认证失败的限流只是减少噪音，不是防爆破的唯一手段。

use std::collections::HashMap;
use std::hash::Hash;
use std::net::IpAddr;
use std::sync::Mutex;

const MINUTE: i64 = 60_000;
const AUTH_WINDOW: i64 = 10 * MINUTE;
const CREATE_WINDOW: i64 = 60 * MINUTE;
/// 表超过这么大时清掉过期的窗口
const PRUNE_AT: usize = 10_000;
/// 表最多这么多项
pub const MAX_ENTRIES: usize = 100_000;

/// 一张「键 → (窗口开始, 次数)」的表。
struct Table<K> {
    map: HashMap<K, (i64, u32)>,
    window: i64,
    last_prune: i64,
}

impl<K: Hash + Eq + Clone> Table<K> {
    fn new(window: i64) -> Self {
        Self {
            map: HashMap::new(),
            window,
            last_prune: i64::MIN,
        }
    }

    fn prune(&mut self, now: i64) {
        if self.map.len() > PRUNE_AT && now.saturating_sub(self.last_prune) >= self.window {
            let w = self.window;
            self.map
                .retain(|_, (start, _)| now.saturating_sub(*start) < w);
            self.last_prune = now;
        }
    }

    /// 当前窗口里的次数（过期的算 0）和窗口结束的时间。
    fn get(&self, k: &K, now: i64) -> Option<(u32, i64)> {
        let (start, n) = self.map.get(k)?;
        (now.saturating_sub(*start) < self.window).then_some((*n, start + self.window))
    }

    /// 加一次，返回加完后的次数。表满了、记不下时返回 `None`。
    fn bump(&mut self, k: &K, now: i64) -> Option<u32> {
        self.prune(now);
        if !self.map.contains_key(k) && self.map.len() >= MAX_ENTRIES {
            return None;
        }
        let e = self.map.entry(k.clone()).or_insert((now, 0));
        if now.saturating_sub(e.0) >= self.window {
            *e = (now, 0);
        }
        e.1 = e.1.saturating_add(1);
        Some(e.1)
    }

    fn len(&self) -> usize {
        self.map.len()
    }
}

pub struct Limiter {
    spaces: Mutex<Table<String>>,
    auth: Mutex<Table<IpAddr>>,
    creates: Mutex<Table<IpAddr>>,
}

impl Default for Limiter {
    fn default() -> Self {
        Self {
            spaces: Mutex::new(Table::new(MINUTE)),
            auth: Mutex::new(Table::new(AUTH_WINDOW)),
            creates: Mutex::new(Table::new(CREATE_WINDOW)),
        }
    }
}

fn secs_until(end: i64, now: i64) -> u64 {
    (end.saturating_sub(now).max(0) as u64)
        .div_ceil(1000)
        .max(1)
}

impl Limiter {
    /// 记一次请求；超了返回要等几秒。
    pub fn space_request(&self, space: &str, now: i64, per_minute: u32) -> Option<u64> {
        let mut t = self.spaces.lock().ok()?;
        let key = space.to_string();
        if let Some((n, end)) = t.get(&key, now) {
            if n >= per_minute {
                return Some(secs_until(end, now));
            }
        }
        t.bump(&key, now);
        None
    }

    /// 记一次认证失败（凭证不对、邀请码不对）。
    pub fn auth_failed(&self, ip: IpAddr, now: i64) {
        if let Ok(mut t) = self.auth.lock() {
            t.bump(&ip, now);
        }
    }

    /// 这个 IP 的认证失败到上限了吗（返回要等几秒）。只用来挡**又一次失败的**请求，凭证对的照常放行。
    pub fn auth_blocked(&self, ip: IpAddr, now: i64, limit: u32) -> Option<u64> {
        let t = self.auth.lock().ok()?;
        let (n, end) = t.get(&ip, now)?;
        (n >= limit).then(|| secs_until(end, now))
    }

    /// 要新建一个同步空间：这个 IP 这一小时建得太多了就返回要等几秒，否则记一次。
    pub fn space_created(&self, ip: IpAddr, now: i64, per_hour: u32) -> Option<u64> {
        let mut t = self.creates.lock().ok()?;
        if let Some((n, end)) = t.get(&ip, now) {
            if n >= per_hour {
                return Some(secs_until(end, now));
            }
        }
        t.bump(&ip, now);
        None
    }

    /// 几张表现在各有多少项（测试用）。
    pub fn sizes(&self) -> (usize, usize, usize) {
        (
            self.spaces.lock().map(|t| t.len()).unwrap_or(0),
            self.auth.lock().map(|t| t.len()).unwrap_or(0),
            self.creates.lock().map(|t| t.len()).unwrap_or(0),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::Ipv4Addr;

    fn ip(i: u32) -> IpAddr {
        IpAddr::V4(Ipv4Addr::from(i))
    }

    #[test]
    fn tables_stay_bounded_under_many_addresses() {
        let l = Limiter::default();
        // 大量不同地址在同一个窗口里失败：表封顶，不会一直长
        for i in 0..(MAX_ENTRIES as u32 + 5_000) {
            l.auth_failed(ip(i), 1_000);
        }
        assert_eq!(l.sizes().1, MAX_ENTRIES);
        // 记不下的地址不会被误封，已经在表里的照常计数
        assert!(l
            .auth_blocked(ip(MAX_ENTRIES as u32 + 1), 1_000, 1)
            .is_none());
        assert!(l.auth_blocked(ip(0), 1_000, 1).is_some());
        // 窗口过去以后，下一次记录时清掉过期的
        l.auth_failed(ip(7), 1_000 + AUTH_WINDOW);
        assert_eq!(l.sizes().1, 1);
    }

    #[test]
    fn space_creation_is_limited_per_address() {
        let l = Limiter::default();
        for _ in 0..3 {
            assert!(l.space_created(ip(1), 0, 3).is_none());
        }
        assert!(l.space_created(ip(1), 0, 3).is_some());
        assert!(l.space_created(ip(2), 0, 3).is_none());
        assert!(l.space_created(ip(1), CREATE_WINDOW, 3).is_none());
    }
}
