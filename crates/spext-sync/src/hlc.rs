//! 混合逻辑时钟（HLC）：64 位，高 48 位是毫秒，低 16 位是计数。见 docs/sync-protocol.md「合并规则」。

use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::Arc;

/// 计数占的位数。
pub const COUNTER_BITS: u32 = 16;

/// 版本号的上限（毫秒部分约到公元 4199 年）。时钟、触发器、合并都饱和在这里，不会溢出成负数或浮点。
/// 离 `i64::MAX` 留了很大的余量：SQLite 的整数列是有符号 64 位，`hlc + 1` 溢出后会变成 REAL。
pub const MAX: u64 = 1 << 62;

/// 版本号的毫秒部分最多比「现在」超前多少（协议 §4）。服务端拒收超过的推送，客户端把超过本机时间这么多的记录隔离、
/// 不推进时钟。这样一台时钟拨到很远未来的设备不能把整个同步空间的版本号永久拖过去。
pub const MAX_FUTURE_MS: i64 = 24 * 3600 * 1000;

/// 墙钟（毫秒）。测试里换成 [`ManualClock`]。
pub trait Clock: Send + Sync {
    fn now_ms(&self) -> i64;
}

/// 系统时间。
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now_ms(&self) -> i64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0)
    }
}

/// 手动拨的钟。
#[derive(Debug, Clone, Default)]
pub struct ManualClock(Arc<AtomicI64>);

impl ManualClock {
    pub fn new(ms: i64) -> Self {
        Self(Arc::new(AtomicI64::new(ms)))
    }
    pub fn set(&self, ms: i64) {
        self.0.store(ms, Ordering::SeqCst)
    }
    pub fn advance(&self, ms: i64) {
        self.0.fetch_add(ms, Ordering::SeqCst);
    }
}

impl Clock for ManualClock {
    fn now_ms(&self) -> i64 {
        self.0.load(Ordering::SeqCst)
    }
}

/// 毫秒转成 HLC 的起点（计数为 0）。负数当 0，太大的饱和到 [`MAX`]。
pub fn from_ms(ms: i64) -> u64 {
    ((ms.max(0) as u64).min(MAX >> COUNTER_BITS)) << COUNTER_BITS
}

/// 这个版本号是不是超前「现在」太多（见 [`MAX_FUTURE_MS`]）。
pub fn too_far_ahead(ver: u64, now_ms: i64) -> bool {
    to_ms(ver) > now_ms.saturating_add(MAX_FUTURE_MS)
}

/// HLC 里的毫秒部分。
pub fn to_ms(v: u64) -> i64 {
    (v >> COUNTER_BITS) as i64
}

/// 本地改动一次：`max(上一次 + 1, 墙钟)`，饱和在 [`MAX`]。
pub fn tick(last: u64, now_ms: i64) -> u64 {
    last.saturating_add(1).max(from_ms(now_ms)).min(MAX)
}

/// 版本比较：先比 ver，一样再比设备 id（十六进制字符串的字典序），大的赢。
pub fn newer(a_ver: u64, a_dev: &str, b_ver: u64, b_dev: &str) -> bool {
    (a_ver, a_dev) > (b_ver, b_dev)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tick_is_monotonic_even_when_the_clock_goes_back() {
        let a = tick(0, 1_000);
        assert_eq!(a, from_ms(1_000));
        let b = tick(a, 1_000);
        assert_eq!(b, a + 1);
        let c = tick(b, 500); // 钟往回拨了
        assert!(c > b);
        let d = tick(c, 2_000);
        assert_eq!(d, from_ms(2_000));
        assert_eq!(to_ms(d), 2_000);
    }

    #[test]
    fn the_clock_saturates_instead_of_overflowing() {
        assert_eq!(tick(u64::MAX, 0), MAX);
        assert_eq!(tick(MAX, i64::MAX), MAX);
        assert_eq!(from_ms(i64::MAX), MAX);
        assert_eq!(from_ms(i64::MIN), 0);
        assert!(too_far_ahead(from_ms(1_000 + MAX_FUTURE_MS + 1), 1_000));
        assert!(!too_far_ahead(from_ms(1_000 + MAX_FUTURE_MS), 1_000));
        assert!(!too_far_ahead(u64::MAX, i64::MAX));
    }

    #[test]
    fn device_breaks_ties() {
        assert!(newer(5, "b", 5, "a"));
        assert!(!newer(5, "a", 5, "a"));
        assert!(newer(6, "a", 5, "z"));
    }
}
