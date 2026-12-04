//! 线上格式（JSON over HTTPS），客户端和参考服务端共用。说明见 docs/sync-protocol.md「接口」。
//!
//! 版本号 `ver` 是 64 位 HLC，超过 JavaScript 能精确表示的 2^53，所以在 JSON 里写成十进制字符串。

use serde::{Deserialize, Serialize};

/// 本协议的版本，也是路径前缀 `/v1`。
pub const PROTOCOL_VERSION: u32 = 1;
pub const API_PREFIX: &str = "/v1";

/// 设备 id 放在这个请求头里（注册时也在路径里）。
pub const HEADER_DEVICE: &str = "Spext-Device";
/// 服务端要求邀请码时，新建同步空间的请求带这个头。
pub const HEADER_INVITE: &str = "Spext-Invite";

/// 错误码（响应体的 `error`）。
pub mod code {
    pub const BAD_REQUEST: &str = "bad_request";
    pub const UNAUTHORIZED: &str = "unauthorized";
    pub const INVITE_REQUIRED: &str = "invite_required";
    pub const DEVICE_UNKNOWN: &str = "device_unknown";
    pub const DEVICE_REVOKED: &str = "device_revoked";
    pub const NOT_FOUND: &str = "not_found";
    pub const METHOD_NOT_ALLOWED: &str = "method_not_allowed";
    pub const SPACE_CLOSED: &str = "space_closed";
    pub const PAYLOAD_TOO_LARGE: &str = "payload_too_large";
    pub const RATE_LIMITED: &str = "rate_limited";
    pub const QUOTA_EXCEEDED: &str = "quota_exceeded";
    pub const TOO_MANY_DEVICES: &str = "too_many_devices";
    pub const TOO_MANY_SPACES: &str = "too_many_spaces";
    pub const SERVER_ERROR: &str = "server_error";
    /// 推送的版本号超前服务器时间太多（协议 §4）：推的设备时钟快了
    pub const CLOCK_AHEAD: &str = "clock_ahead";
}

/// 推送结果（每条）。
pub mod status {
    /// 存下了，发了新序号
    pub const STORED: &str = "stored";
    /// 同一个 (ver, device) 已经存过（重复推送），没有新序号
    pub const DUPLICATE: &str = "duplicate";
    /// 服务端已有更新的版本，没存
    pub const STALE: &str = "stale";
}

mod ver_str {
    use serde::{Deserialize, Deserializer, Serializer};
    pub fn serialize<S: Serializer>(v: &u64, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&v.to_string())
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<u64, D::Error> {
        let s = String::deserialize(d)?;
        if s.is_empty() || s.len() > 20 || !s.bytes().all(|b| b.is_ascii_digit()) {
            return Err(serde::de::Error::custom("ver must be a decimal string"));
        }
        s.parse().map_err(serde::de::Error::custom)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Limits {
    /// 请求体最大字节数
    pub max_body_bytes: u64,
    /// 一条记录的密文（解 base64 后）最大字节数
    pub max_record_bytes: u64,
    /// 一次推送最多几条
    pub max_push_records: u32,
    /// 一次拉取最多几条
    pub max_pull_records: u32,
    /// 一个同步空间最多几台设备（含已撤销）
    pub max_devices: u32,
    /// 一个同步空间的存储上限（密文字节数之和）
    pub quota_bytes: u64,
    /// 一个同步空间最多几条记录（含删除标记）
    pub quota_records: u64,
    /// 一个同步空间每分钟最多几个请求
    pub rate_per_minute: u32,
}

/// 服务端报的限制不得低于这些（协议 §5.1）。低于的服务端不合规，客户端拒绝和它同步。
pub mod min_limits {
    pub const BODY_BYTES: u64 = 1 << 20;
    pub const RECORD_BYTES: u64 = 64 << 10;
    pub const PUSH_RECORDS: u32 = 100;
    pub const PULL_RECORDS: u32 = 100;
}

/// 客户端自己用的上限：服务端报得再大，也按这些来（免得一个请求太大、算术溢出）。
pub mod max_limits {
    pub const BODY_BYTES: u64 = 64 << 20;
    pub const PUSH_RECORDS: u32 = 10_000;
    pub const PULL_RECORDS: u32 = 10_000;
}

impl Limits {
    /// 检查服务端报的限制，返回客户端实际用的值：低于协议下限的报错，超过客户端上限的压到上限。
    pub fn effective(&self) -> Result<Limits, String> {
        if self.max_body_bytes < min_limits::BODY_BYTES
            || self.max_record_bytes < min_limits::RECORD_BYTES
            || self.max_push_records < min_limits::PUSH_RECORDS
            || self.max_pull_records < min_limits::PULL_RECORDS
        {
            return Err("server limits are below the protocol minimum".into());
        }
        let max_body_bytes = self.max_body_bytes.min(max_limits::BODY_BYTES);
        Ok(Limits {
            max_body_bytes,
            max_record_bytes: self.max_record_bytes.min(max_body_bytes),
            max_push_records: self.max_push_records.min(max_limits::PUSH_RECORDS),
            max_pull_records: self.max_pull_records.min(max_limits::PULL_RECORDS),
            ..self.clone()
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Info {
    /// 支持的协议版本
    pub protocols: Vec<u32>,
    /// 服务端实现和版本（给人看）
    pub server: String,
    pub limits: Limits,
    /// 新建同步空间要不要邀请码
    pub invite_required: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegisterRequest {
    /// 加密的设备信息（base64）
    pub info: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceEntry {
    pub id: String,
    /// 加密的设备信息（base64）
    pub info: String,
    pub created_at: i64,
    pub last_seen: i64,
    pub revoked: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DevicesResponse {
    pub devices: Vec<DeviceEntry>,
    /// 当前最大序号
    pub head: u64,
    pub server_time: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PushRecord {
    /// 记录 id，32 位小写十六进制
    pub rid: String,
    #[serde(with = "ver_str")]
    pub ver: u64,
    pub deleted: bool,
    /// 密文（base64 标准字母表，带填充）
    pub blob: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PushRequest {
    pub records: Vec<PushRecord>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PushResult {
    pub rid: String,
    pub status: String,
    /// 存下时的序号（`stored`）或已有的那份的序号（`duplicate`、`stale`）
    pub seq: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PushResponse {
    pub results: Vec<PushResult>,
    pub head: u64,
    pub server_time: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PulledRecord {
    pub seq: u64,
    pub rid: String,
    #[serde(with = "ver_str")]
    pub ver: u64,
    pub device: String,
    pub deleted: bool,
    pub blob: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullResponse {
    pub records: Vec<PulledRecord>,
    /// 当前最大序号
    pub head: u64,
    /// 后面还有
    pub more: bool,
    pub server_time: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpaceStatus {
    pub head: u64,
    pub records: u64,
    pub tombstones: u64,
    pub bytes: u64,
    pub devices: u32,
    pub quota_bytes: u64,
    pub quota_records: u64,
    pub server_time: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ErrorBody {
    pub error: String,
    #[serde(default)]
    pub message: String,
}

/// 32 位小写十六进制（空间 id、设备 id、记录 id）。
pub fn is_id(s: &str) -> bool {
    s.len() == 32
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ver_is_a_string_on_the_wire() {
        let r = PushRecord {
            rid: "0".repeat(32),
            ver: u64::MAX,
            deleted: false,
            blob: String::new(),
        };
        let j = serde_json::to_string(&r).unwrap();
        assert!(j.contains("\"ver\":\"18446744073709551615\""), "{j}");
        assert_eq!(serde_json::from_str::<PushRecord>(&j).unwrap(), r);
        for bad in [
            "1",
            "\"-1\"",
            "\"\"",
            "\"1e5\"",
            "\"184467440737095516150\"",
        ] {
            let j = format!(r#"{{"rid":"x","ver":{bad},"deleted":false,"blob":""}}"#);
            assert!(serde_json::from_str::<PushRecord>(&j).is_err(), "{bad}");
        }
    }

    #[test]
    fn limits_below_the_minimum_are_refused_and_huge_ones_capped() {
        let ok = Limits {
            max_body_bytes: 4 << 20,
            max_record_bytes: 256 << 10,
            max_push_records: 500,
            max_pull_records: 1000,
            max_devices: 32,
            quota_bytes: 1,
            quota_records: 1,
            rate_per_minute: 1,
        };
        assert_eq!(ok.effective().unwrap(), ok);
        for bad in [
            Limits {
                max_body_bytes: 0,
                ..ok.clone()
            },
            Limits {
                max_record_bytes: 0,
                ..ok.clone()
            },
            Limits {
                max_push_records: 0,
                ..ok.clone()
            },
            Limits {
                max_pull_records: 99,
                ..ok.clone()
            },
        ] {
            assert!(bad.effective().is_err(), "{bad:?}");
        }
        let huge = Limits {
            max_body_bytes: u64::MAX,
            max_record_bytes: u64::MAX,
            max_push_records: u32::MAX,
            max_pull_records: u32::MAX,
            ..ok
        }
        .effective()
        .unwrap();
        assert_eq!(huge.max_body_bytes, max_limits::BODY_BYTES);
        assert_eq!(huge.max_record_bytes, max_limits::BODY_BYTES);
        assert_eq!(huge.max_push_records, max_limits::PUSH_RECORDS);
    }

    #[test]
    fn ids() {
        assert!(is_id(&"a".repeat(32)));
        assert!(!is_id(&"A".repeat(32)));
        assert!(!is_id(&"a".repeat(31)));
        assert!(!is_id(&"g".repeat(32)));
    }
}
