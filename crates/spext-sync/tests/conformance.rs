//! 对任意服务端跑一致性测试：`SPEXT_SYNC_TEST_SERVER=<地址> cargo test --test conformance -- --nocapture`。
//! 没设环境变量时跳过（参考服务端的一致性测试在 server/tests/conformance.rs，起一个本机进程跑）。

use spext_sync::conformance;
use spext_sync::transport::UreqClient;
use std::sync::Arc;
use std::time::Duration;

#[test]
fn conformance_against_env_server() {
    let Ok(base) = std::env::var("SPEXT_SYNC_TEST_SERVER") else {
        eprintln!("SPEXT_SYNC_TEST_SERVER not set; skipping");
        return;
    };
    let invite = std::env::var("SPEXT_SYNC_TEST_INVITE").ok();
    let checks = conformance::run(
        &base,
        Arc::new(UreqClient::new(Duration::from_secs(30))),
        invite.as_deref(),
    );
    let mut failed = 0;
    for c in &checks {
        match &c.result {
            Ok(()) => println!("ok    {}", c.name),
            Err(e) => {
                failed += 1;
                println!("FAIL  {}: {e}", c.name);
            }
        }
    }
    assert_eq!(failed, 0, "{failed} of {} checks failed", checks.len());
}
