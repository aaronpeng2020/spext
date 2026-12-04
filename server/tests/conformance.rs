//! 起一个真的参考服务端进程，跑协议一致性测试（spext_sync::conformance）。

mod common;

use spext_sync::conformance;
use spext_sync::transport::UreqClient;
use std::sync::Arc;
use std::time::Duration;

#[test]
fn reference_server_passes_conformance() {
    let dir = tempfile::tempdir().unwrap();
    // 一致性测试从同一个地址建二十来个空间：放宽每小时建空间的限速
    let mut server =
        common::ServerProcess::start(&dir.path().join("s.db"), &["--spaces-per-hour", "1000"]);
    let checks = conformance::run(
        &server.url,
        Arc::new(UreqClient::new(Duration::from_secs(30))),
        None,
    );
    let failed: Vec<String> = checks
        .iter()
        .filter_map(|c| c.result.as_ref().err().map(|e| format!("{}: {e}", c.name)))
        .collect();
    server.stop();
    assert!(checks.len() >= 18, "only {} checks", checks.len());
    assert!(failed.is_empty(), "failed:\n{}", failed.join("\n"));
}
