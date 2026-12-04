//! 混合逻辑时钟（HLC）：64 位，高 48 位是毫秒，低 16 位是计数。见 docs/sync-protocol.md「合并规则」。

use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::Arc;

/// 计数占的位数。
pub const COUNTER_BITS: u32 = 16;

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

/// 毫秒转成 HLC 的起点（计数为 0）。负数当 0。
pub fn from_ms(ms: i64) -> u64 {
    (ms.max(0) as u64) << COUNTER_BITS
}

/// HLC 里的毫秒部分。
pub fn to_ms(v: u64) -> i64 {
    (v >> COUNTER_BITS) as i64
}

/// 本地改动一次：`max(上一次 + 1, 墙钟)`。
pub fn tick(last: u64, now_ms: i64) -> u64 {
    (last + 1).max(from_ms(now_ms))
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
    fn device_breaks_ties() {
        assert!(newer(5, "b", 5, "a"));
        assert!(!newer(5, "a", 5, "a"));
        assert!(newer(6, "a", 5, "z"));
    }
}
