//! SPEXT 自己的自动更新通道（M7）。
//!
//! 更新清单是 GitHub Releases 上的 `latest.json`（地址写在 `tauri.conf.json` 的
//! `plugins.updater.endpoints`），更新包由发布流水线（`.github/workflows/spext-release.yml`）
//! 用更新私钥签名，应用用编译进去的公钥（`plugins.updater.pubkey`）验签。
//!
//! **没配公钥就保持关闭**：`tauri.conf.json` 里公钥是空串或没有更新地址时，[`disabled`] 返回
//! `true`，走上游给 Nix 包用的「强制关闭」路径（前端不检查、托盘没有「检查更新」、设置里锁定）。
//! 主人生成密钥对、把公钥填进去之后（步骤见 docs/release-checklist.md「更新密钥」），
//! 下一个构建自动打开。上游 Handy 的地址和公钥绝不能出现在这里（见 docs/upstream.md）。

use std::sync::OnceLock;

/// 编译时带进来的 Tauri 配置（和 Tauri 自己编进去的是同一份）。
const TAURI_CONF: &str = include_str!("../../tauri.conf.json");

/// 上游 Handy 的更新地址里会出现的字样；配置里有它就当作没配（防止合并上游时被带回来）。
const UPSTREAM_MARKERS: [&str; 2] = ["cjpais/Handy", "handy.computer"];

/// 自动更新是不是关着。
pub fn disabled() -> bool {
    static DISABLED: OnceLock<bool> = OnceLock::new();
    *DISABLED.get_or_init(|| !configured(TAURI_CONF))
}

/// 配置里有 SPEXT 自己的公钥和更新地址。
fn configured(conf: &str) -> bool {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(conf) else {
        return false;
    };
    let updater = &value["plugins"]["updater"];
    let pubkey = updater["pubkey"].as_str().unwrap_or("").trim();
    let endpoints: Vec<&str> = updater["endpoints"]
        .as_array()
        .map(|a| a.iter().filter_map(|e| e.as_str()).collect())
        .unwrap_or_default();
    !pubkey.is_empty()
        && !endpoints.is_empty()
        && endpoints.iter().all(|e| e.starts_with("https://"))
        && !endpoints
            .iter()
            .any(|e| UPSTREAM_MARKERS.iter().any(|m| e.contains(m)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn conf(pubkey: &str, endpoints: &[&str]) -> String {
        serde_json::json!({ "plugins": { "updater": { "pubkey": pubkey, "endpoints": endpoints } } })
            .to_string()
    }

    const SPEXT: &str =
        "https://github.com/aaronpeng2020/spext/releases/latest/download/latest.json";

    #[test]
    fn current_build_keeps_updater_off_until_pubkey_is_set() {
        // 仓库里的配置现在没有公钥：必须是关的
        let value: serde_json::Value = serde_json::from_str(TAURI_CONF).unwrap();
        let pubkey = value["plugins"]["updater"]["pubkey"].as_str().unwrap();
        assert_eq!(disabled(), pubkey.trim().is_empty());
    }

    #[test]
    fn needs_both_pubkey_and_endpoint() {
        assert!(!configured(&conf("", &[SPEXT])));
        assert!(!configured(&conf("   ", &[SPEXT])));
        assert!(!configured(&conf("dW50cnVzdGVkIGNvbW1lbnQ", &[])));
        assert!(configured(&conf("dW50cnVzdGVkIGNvbW1lbnQ", &[SPEXT])));
    }

    #[test]
    fn rejects_upstream_and_plain_http_endpoints() {
        let key = "dW50cnVzdGVkIGNvbW1lbnQ";
        assert!(!configured(&conf(
            key,
            &["https://github.com/cjpais/Handy/releases/latest/download/latest.json"]
        )));
        assert!(!configured(&conf(key, &["http://example.com/latest.json"])));
        assert!(!configured("not json"));
    }
}
