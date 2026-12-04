//! 规模测试：一台设备有很多历史和词条，第一次同步（推上去、另一台全量拉下来）要多久、流量多大、
//! 服务端库多大；之后改一条，增量同步要多久。走真的服务端进程和 HTTP（本机回环）。
//!
//! CI 里跑小规模（2000 条历史、300 个词）确认流程通；实测用：
//! `cargo test --release --test scale -- --ignored --nocapture`（5 万条历史、3000 个词，
//! 可用 `SPEXT_SYNC_SCALE_ENTRIES`、`SPEXT_SYNC_SCALE_TERMS` 改）。
//!
//! 设了 `SPEXT_SYNC_SCALE_SERVER`（和要邀请码时的 `SPEXT_SYNC_SCALE_INVITE`）就不起自己的服务端进程，
//! 对那个地址跑（例如本机 `wrangler dev` 起的 Workers 版，见 server/workers/README.md），这时不量服务端库的大小。

mod common;

use common::{add_entry, snapshot, DeviceFiles, ServerProcess};
use spext_core::lexicon::{PairSource, Source};
use spext_sync::hlc::SystemClock;
use spext_sync::transport::UreqClient;
use spext_sync::{Account, Engine, SyncKey};
use std::sync::Arc;
use std::time::{Duration, Instant};

fn env_or(name: &str, default: usize) -> usize {
    std::env::var(name)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

const SENTENCES: &[&str] = &[
    "明天下午三点在三楼会议室开会，记得把上周的数据带上",
    "帮我把这个会话的内容整理一下发给产品组",
    "这个功能先别上线，等测试那边确认没问题再说",
    "Tauri 的窗口在 Windows 上有时候不刷新，需要再看一下",
    "今天的周报写好了，主要是同步和词库这两块",
    "下周一之前把合同的修改意见发给对方律师",
];

fn engine(files: &DeviceFiles) -> Engine {
    Engine::open(
        &files.paths(),
        Arc::new(UreqClient::new(Duration::from_secs(120))),
        Arc::new(SystemClock),
        None,
    )
    .unwrap()
}

fn account(server: &str, key: &SyncKey, name: &str) -> Account {
    Account {
        server: server.into(),
        key: key.clone(),
        invite: std::env::var("SPEXT_SYNC_SCALE_INVITE").ok(),
        device_name: name.into(),
        platform: "test".into(),
    }
}

fn fill(files: &DeviceFiles, entries: usize, terms: usize) {
    let mut h = files.history();
    let tx = h.transaction().unwrap();
    for i in 0..entries {
        let s = SENTENCES[i % SENTENCES.len()];
        add_entry(
            &tx,
            &format!("handy-{}.wav", 1_700_000_000 + i),
            1_700_000_000 + i as i64,
            &format!("{s}（第 {i} 条）"),
        );
        if i % 3 == 0 {
            tx.execute(
                "INSERT INTO spext_entry_corrections (file_name, status, reason, latency_ms) VALUES (?1, 'applied', NULL, 420)",
                [format!("handy-{}.wav", 1_700_000_000 + i)],
            )
            .unwrap();
        }
    }
    tx.commit().unwrap();
    let st = files.store();
    for i in 0..terms {
        let id = st
            .add_term(
                &format!("术语{i}"),
                if i % 2 == 0 {
                    Source::Manual
                } else {
                    Source::History
                },
            )
            .unwrap()
            .unwrap();
        if i % 4 == 0 {
            st.bump_usage(&[id], 1).unwrap();
        }
        if i % 10 == 0 {
            st.add_pair(
                &format!("树鱼{i}"),
                &format!("术语{i}"),
                PairSource::Learned,
                false,
                2,
                Some("一个例子"),
            )
            .unwrap();
        }
    }
}

fn dir_size(p: &std::path::Path) -> u64 {
    std::fs::read_dir(p)
        .unwrap()
        .filter_map(|e| e.ok())
        .filter_map(|e| e.metadata().ok())
        .filter(|m| m.is_file())
        .map(|m| m.len())
        .sum()
}

fn run(entries: usize, terms: usize, print: bool) {
    let sdir = tempfile::tempdir().unwrap();
    let external = std::env::var("SPEXT_SYNC_SCALE_SERVER").ok();
    let mut server = external
        .is_none()
        .then(|| ServerProcess::start(&sdir.path().join("server.db"), &["--quota-mb", "2048"]));
    let url = match (&external, &server) {
        (Some(u), _) => u.clone(),
        (None, Some(s)) => s.url.clone(),
        (None, None) => unreachable!(),
    };
    let key = SyncKey::generate();

    let a_files = DeviceFiles::new();
    fill(&a_files, entries, terms);
    let local_size = dir_size(a_files.dir.path());
    let mut a = engine(&a_files);
    a.set_account(account(&url, &key, "A")).unwrap();
    let t = Instant::now();
    let ra = a.sync().unwrap();
    let first_push = t.elapsed();

    let b_files = DeviceFiles::new();
    let mut b = engine(&b_files);
    b.set_account(account(&url, &key, "B")).unwrap();
    let t = Instant::now();
    let rb = b.sync().unwrap();
    let first_pull = t.elapsed();
    assert_eq!(rb.applied, ra.pushed, "{rb:?}");
    assert_eq!(snapshot(&a_files).entries.len(), entries);
    assert_eq!(snapshot(&a_files), snapshot(&b_files));

    // 增量：A 改一条，A 同步、B 同步。第一次之后再测 5 次取中位数（第一次会碰上大事务之后的 WAL 检查点）
    let mut incs = vec![];
    let (mut inc_up, mut inc_down) = (0, 0);
    for round in 0..6 {
        a_files
            .history()
            .execute(
                "UPDATE transcription_history SET saved = 1 - saved WHERE file_name = ?1",
                [format!("handy-{}.wav", 1_700_000_000 + entries / 2 + round)],
            )
            .unwrap();
        let t = Instant::now();
        let ia = a.sync().unwrap();
        let tp = t.elapsed();
        let t = Instant::now();
        let ib = b.sync().unwrap();
        let tl = t.elapsed();
        assert_eq!((ia.pushed, ib.applied), (1, 1));
        inc_up = ia.bytes_up;
        inc_down = ib.bytes_down;
        incs.push((tp, tl));
    }
    let first_inc = incs[0];
    let mut rest: Vec<_> = incs[1..].to_vec();
    rest.sort_by_key(|(p, l)| *p + *l);
    let median_inc = rest[rest.len() / 2];
    assert_eq!(snapshot(&a_files), snapshot(&b_files));
    // 没有改动时的一次同步
    let t = Instant::now();
    let idle = b.sync().unwrap();
    let idle_time = t.elapsed();
    assert_eq!(idle.pushed + idle.applied, 0);

    if let Some(s) = server.as_mut() {
        s.stop();
    }
    let server_size = dir_size(sdir.path());
    if print {
        let mb = |b: u64| b as f64 / 1_048_576.0;
        println!(
            "--- {entries} 条历史、{terms} 个词：共 {} 条记录 ---",
            ra.pushed
        );
        println!("本地库（三个 .db，含 WAL）: {:.1} MB", mb(local_size));
        println!(
            "首次推送: {:.2}s，上行 {:.1} MB，下行 {:.2} MB，{} 个请求",
            first_push.as_secs_f64(),
            mb(ra.bytes_up),
            mb(ra.bytes_down),
            ra.requests
        );
        println!(
            "新设备全量拉取: {:.2}s，下行 {:.1} MB，上行 {:.2} MB，{} 个请求",
            first_pull.as_secs_f64(),
            mb(rb.bytes_down),
            mb(rb.bytes_up),
            rb.requests
        );
        match &external {
            Some(u) => println!("服务端: {u}（外部，不量库的大小）"),
            None => println!("服务端库: {:.1} MB", mb(server_size)),
        }
        let ms = |d: Duration| d.as_secs_f64() * 1000.0;
        println!(
            "增量一条（第一次）: 推 {:.1} ms，拉 {:.1} ms",
            ms(first_inc.0),
            ms(first_inc.1)
        );
        println!(
            "增量一条（之后的中位数）: 推 {:.1} ms（上行 {inc_up} 字节），拉 {:.1} ms（下行 {inc_down} 字节）",
            ms(median_inc.0),
            ms(median_inc.1)
        );
        println!("没有改动的一次同步: {:.1} ms", ms(idle_time));
    }
}

#[test]
fn small_scale_round_trip() {
    run(2000, 300, false);
}

#[test]
#[ignore]
fn scale_50k_history() {
    run(
        env_or("SPEXT_SYNC_SCALE_ENTRIES", 50_000),
        env_or("SPEXT_SYNC_SCALE_TERMS", 3_000),
        true,
    );
}
