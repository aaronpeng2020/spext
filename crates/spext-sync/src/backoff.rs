//! 失败重试的等待时间：指数退避加抖动，服务端给了 `Retry-After` 就按它。

use crate::engine::SyncError;
use std::time::Duration;

#[derive(Debug, Clone)]
pub struct Backoff {
    attempt: u32,
    pub base: Duration,
    pub max: Duration,
}

impl Default for Backoff {
    fn default() -> Self {
        Self {
            attempt: 0,
            base: Duration::from_secs(5),
            max: Duration::from_secs(30 * 60),
        }
    }
}

impl Backoff {
    pub fn attempts(&self) -> u32 {
        self.attempt
    }

    pub fn on_success(&mut self) {
        self.attempt = 0;
    }

    /// 失败一次，返回下次多久后再试；`None` 是不该自动重试（要用户处理：密钥错、设备被撤销、空间关了……）。
    /// `jitter` 是 0～1 的随机数（测试里固定）。
    pub fn on_error(&mut self, err: &SyncError, jitter: f64) -> Option<Duration> {
        if !err.is_transient() {
            return None;
        }
        self.attempt = self.attempt.saturating_add(1);
        let exp = self.base.as_secs_f64() * 2f64.powi(self.attempt.min(20) as i32 - 1);
        let capped = exp.min(self.max.as_secs_f64());
        // ±20% 抖动，免得很多设备同时重试
        let d = capped * (0.8 + 0.4 * jitter.clamp(0.0, 1.0));
        let d = Duration::from_secs_f64(d);
        Some(match err.retry_after() {
            Some(s) => d
                .max(Duration::from_secs(s))
                .min(self.max.max(Duration::from_secs(s))),
            None => d,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transport::ApiError;

    #[test]
    fn grows_and_resets() {
        let mut b = Backoff::default();
        let net = SyncError::Api(ApiError::Network("down".into()));
        let d1 = b.on_error(&net, 0.5).unwrap();
        let d2 = b.on_error(&net, 0.5).unwrap();
        let d3 = b.on_error(&net, 0.5).unwrap();
        assert_eq!(d1, Duration::from_secs(5));
        assert_eq!(d2, Duration::from_secs(10));
        assert_eq!(d3, Duration::from_secs(20));
        for _ in 0..30 {
            b.on_error(&net, 1.0);
        }
        assert!(b.on_error(&net, 1.0).unwrap() <= Duration::from_secs(36 * 60));
        b.on_success();
        assert_eq!(b.on_error(&net, 0.5).unwrap(), Duration::from_secs(5));
    }

    #[test]
    fn honours_retry_after_and_stops_on_permanent_errors() {
        let mut b = Backoff::default();
        let limited = SyncError::Api(ApiError::Status {
            status: 429,
            code: "rate_limited".into(),
            message: String::new(),
            retry_after: Some(120),
        });
        assert_eq!(b.on_error(&limited, 0.5).unwrap(), Duration::from_secs(120));
        assert_eq!(b.on_error(&SyncError::Revoked, 0.5), None);
        assert_eq!(b.on_error(&SyncError::Unauthorized, 0.5), None);
    }
}
