//! 随机化测试：三台模拟设备（真实的 SQLite 库、各自的时钟偏差），随机增删改、随机的拉 / 推顺序、
//! 请求发不出去、服务端处理了但响应丢了（之后重复推送），最后都同步几轮：三台的数据一致，
//! 使用次数、改正次数、否定次数之和等于各设备实际加的次数（不丢不重）。
//! 服务端在进程内（真实的服务逻辑和 SQLite，不走 HTTP，方便注入故障）。
//!
//! 种子数和步数：`SPEXT_SYNC_RANDOM_SEEDS`、`SPEXT_SYNC_RANDOM_STEPS`（默认 12 × 250），
//! 从哪个种子开始：`SPEXT_SYNC_RANDOM_FIRST`（复现失败用）。

mod common;

use common::{add_entry, snapshot, DeviceFiles, InProc};
use serde_json::json;
use spext_core::lexicon::{PairSource, Source};
use spext_sync::docs::SharedDocs;
use spext_sync::hlc::ManualClock;
use spext_sync::{Account, Engine, SyncKey};
use spext_sync_server::service::{Config, Service};
use spext_sync_server::store::Store;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::Arc;

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        // xorshift64*
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    fn pick<'a, T>(&mut self, v: &'a [T]) -> &'a T {
        &v[self.below(v.len() as u64) as usize]
    }
}

const WORDS: &[&str] = &[
    "会话", "绘画", "SPEXT", "机型", "记性", "再现", "在线", "Tauri",
];
const PAIRS: &[(&str, &str)] = &[("绘画", "会话"), ("记性", "机型"), ("在线", "再现")];

struct Sim {
    files: DeviceFiles,
    docs: SharedDocs,
    engine: Engine,
    net: Arc<InProc>,
    clock: ManualClock,
    skew: i64,
    entries: Vec<String>,
}

#[derive(Default)]
struct Expected {
    uses: BTreeMap<String, u64>,
    pair_counts: BTreeMap<(String, String), (u64, u64)>,
}

fn usage_sums(files: &DeviceFiles) -> BTreeMap<String, u64> {
    let c = rusqlite::Connection::open(files.dir.path().join("spext.db")).unwrap();
    let out = c.prepare(
        "SELECT l.term, SUM(u.uses) FROM lexicon_usage u JOIN lexicon l ON l.id = u.term_id GROUP BY l.term_key",
    )
    .unwrap()
    .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)? as u64)))
    .unwrap()
    .collect::<rusqlite::Result<BTreeMap<_, _>>>()
    .unwrap();
    out
}

fn pair_sums(files: &DeviceFiles) -> BTreeMap<(String, String), (u64, u64)> {
    let c = rusqlite::Connection::open(files.dir.path().join("spext.db")).unwrap();
    let out = c
        .prepare(
            "SELECT p.wrong, p.right, SUM(n.count), SUM(n.rejected) FROM correction_counts n
         JOIN corrections p ON p.id = n.pair_id GROUP BY p.wrong_key, p.right_key",
        )
        .unwrap()
        .query_map([], |r| {
            Ok((
                (r.get::<_, String>(0)?, r.get::<_, String>(1)?),
                (r.get::<_, i64>(2)? as u64, r.get::<_, i64>(3)? as u64),
            ))
        })
        .unwrap()
        .collect::<rusqlite::Result<BTreeMap<_, _>>>()
        .unwrap()
        .into_iter()
        .filter(|(_, v)| *v != (0, 0))
        .collect();
    out
}

fn run(seed: u64, steps: usize) {
    let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let now = Arc::new(AtomicI64::new(1_760_000_000_000));
    let n2 = now.clone();
    let svc = Arc::new(Service::new(
        Store::open_in_memory().unwrap(),
        Config::default(),
        Arc::new(move || n2.load(Ordering::SeqCst)),
    ));
    let key = SyncKey::generate();
    let skews = [0i64, -5 * 60_000, 2 * 3_600_000];
    let mut devs: Vec<Sim> = skews
        .iter()
        .enumerate()
        .map(|(i, &skew)| {
            let files = DeviceFiles::new();
            let docs = SharedDocs::default();
            let net = Arc::new(InProc::new(svc.clone()));
            let clock = ManualClock::new(now.load(Ordering::SeqCst) + skew);
            let mut engine = Engine::open(
                &files.paths(),
                net.clone(),
                Arc::new(clock.clone()),
                Some(Box::new(docs.clone())),
            )
            .unwrap();
            engine.options.page_size = 7 + i as u32 * 5; // 小页，多翻页
            engine.options.push_batch = 5 + i * 4;
            engine
                .set_account(Account {
                    server: "http://127.0.0.1".into(),
                    key: key.clone(),
                    invite: None,
                    device_name: format!("dev{i}"),
                    platform: "test".into(),
                })
                .unwrap();
            Sim {
                files,
                docs,
                engine,
                net,
                clock,
                skew,
                entries: vec![],
            }
        })
        .collect();
    let mut exp = Expected::default();
    let mut file_no = 0u64;

    for step in 0..steps {
        let t = now.fetch_add(rng.below(3_000) as i64 + 1, Ordering::SeqCst);
        let di = rng.below(3) as usize;
        let d = &mut devs[di];
        d.clock.set(t + d.skew);
        d.engine.set_fake_db_time(Some(t + d.skew)).unwrap();
        let store = d.files.store();
        let op = rng.below(20);
        match op {
            0 | 1 => {
                let w = *rng.pick(WORDS);
                let src = if rng.below(2) == 0 {
                    Source::Manual
                } else {
                    Source::History
                };
                let _ = store.add_term(w, src);
            }
            2 => {
                let w = *rng.pick(WORDS);
                if let Ok(Some(id)) = store.term_id(w) {
                    store.delete_term(&id).unwrap();
                }
            }
            3 | 4 => {
                let w = *rng.pick(WORDS);
                if let Ok(Some(id)) = store.term_id(w) {
                    let k = rng.below(3) + 1;
                    for _ in 0..k {
                        store.bump_usage(std::slice::from_ref(&id), t).unwrap();
                    }
                    *exp.uses.entry(w.to_string()).or_default() += k;
                }
            }
            5 => {
                let (w, r) = *rng.pick(PAIRS);
                let ctx = format!("{w} 的例子 {step}");
                if store
                    .add_pair(w, r, PairSource::Learned, false, 1, Some(&ctx))
                    .is_ok()
                {
                    exp.pair_counts.entry((w.into(), r.into())).or_default().0 += 1;
                }
            }
            6 | 7 => {
                let (w, r) = *rng.pick(PAIRS);
                if let Ok(Some(p)) = store.pair_state(w, r) {
                    let (c, rj) = (rng.below(3) as i64, rng.below(2) as i64);
                    store.bump_pair(&p.id, c, rj).unwrap();
                    let e = exp.pair_counts.entry((w.into(), r.into())).or_default();
                    e.0 += c as u64;
                    e.1 += rj as u64;
                }
            }
            8 => {
                let (w, r) = *rng.pick(PAIRS);
                if let Ok(Some(p)) = store.pair_state(w, r) {
                    match rng.below(3) {
                        0 => store.set_pair_disabled(&p.id, rng.below(2) == 0).unwrap(),
                        1 => store.update_pair(&p.id, w, r, rng.below(2) == 0).unwrap(),
                        _ => store.delete_pair(&p.id).unwrap(),
                    }
                }
            }
            9 => {
                store
                    .add_accepted(&format!("联想 {step}"), "app", t)
                    .unwrap();
            }
            10 | 11 => {
                // 偶尔用撞名的文件名（两台设备同一秒录的）
                file_no += 1;
                let name = if rng.below(5) == 0 {
                    format!("handy-{}.wav", file_no / 2)
                } else {
                    format!("handy-{}-{file_no}.wav", di)
                };
                let h = d.files.history();
                let exists: bool = h
                    .query_row(
                        "SELECT COUNT(*) > 0 FROM transcription_history WHERE file_name = ?1",
                        [&name],
                        |r| r.get(0),
                    )
                    .unwrap();
                if !exists {
                    add_entry(&h, &name, t / 1000, &format!("第 {step} 步 设备 {di}"));
                    d.entries.push(name);
                }
            }
            12 => {
                let h = d.files.history();
                let off = rng.below(1 << 20) as i64;
                h.execute(
                    "UPDATE transcription_history SET saved = 1 - saved WHERE id = (SELECT id FROM transcription_history ORDER BY id
                       LIMIT 1 OFFSET ?1 % MAX((SELECT COUNT(*) FROM transcription_history), 1))",
                    [off],
                )
                .unwrap();
            }
            13 => {
                let h = d.files.history();
                let off = rng.below(1 << 20) as i64;
                let f: Option<String> = h
                    .query_row(
                        "SELECT file_name FROM transcription_history ORDER BY id
                         LIMIT 1 OFFSET ?1 % MAX((SELECT COUNT(*) FROM transcription_history), 1)",
                        [off],
                        |r| r.get(0),
                    )
                    .ok();
                if let Some(f) = f {
                    h.execute(
                        "INSERT INTO spext_entry_edits (file_name, id, edited_text, source, created_at, updated_at)
                         VALUES (?1, 'x', ?2, 'history', ?3, ?3)
                         ON CONFLICT(file_name) DO UPDATE SET edited_text = excluded.edited_text,
                            updated_at = excluded.updated_at, deleted = 0",
                        rusqlite::params![f, format!("改于 {step}"), t],
                    )
                    .unwrap();
                }
            }
            14 => {
                // 用户删除
                let h = d.files.history();
                let off = rng.below(1 << 20) as i64;
                let f: Option<String> = h
                    .query_row(
                        "SELECT file_name FROM transcription_history ORDER BY id
                         LIMIT 1 OFFSET ?1 % MAX((SELECT COUNT(*) FROM transcription_history), 1)",
                        [off],
                        |r| r.get(0),
                    )
                    .ok();
                if let Some(f) = f {
                    spext_sync::hooks::entry_deleted(&h, &f).unwrap();
                    h.execute(
                        "DELETE FROM transcription_history WHERE file_name = ?1",
                        [&f],
                    )
                    .unwrap();
                }
            }
            15 => {
                let mut docs = d.docs.0.lock().unwrap();
                let k = format!("mode-{}", rng.below(3));
                if rng.below(4) == 0 {
                    docs.items.remove(&("mode".into(), k));
                } else {
                    docs.items
                        .insert(("mode".into(), k), json!({"name": format!("模式 {step}")}));
                }
            }
            16 => {
                d.net.fail_before.store(1, Ordering::SeqCst);
                if let Err(e) = d.engine.sync() {
                    assert!(e.is_transient(), "seed {seed} step {step}: {e:?}");
                }
            }
            17 => {
                // 服务端处理了，响应丢了：下次重复推送
                d.net
                    .fail_after
                    .store(1 + rng.below(2) as u32, Ordering::SeqCst);
                if let Err(e) = d.engine.sync() {
                    assert!(e.is_transient(), "seed {seed} step {step}: {e:?}");
                }
            }
            18 => {
                let r = if rng.below(2) == 0 {
                    d.engine.pull_only()
                } else {
                    d.engine.push_only()
                };
                if let Err(e) = r {
                    assert!(e.is_transient(), "seed {seed} step {step}: {e:?}");
                }
            }
            _ => {
                // 上一步注入的故障可能还没用完：只允许网络类（可重试）的错误
                if let Err(e) = d.engine.sync() {
                    assert!(e.is_transient(), "seed {seed} step {step}: {e:?}");
                }
            }
        }
    }

    // 网络恢复，所有设备同步几轮
    for d in devs.iter_mut() {
        d.net.fail_before.store(0, Ordering::SeqCst);
        d.net.fail_after.store(0, Ordering::SeqCst);
    }
    for _ in 0..3 {
        for d in devs.iter_mut() {
            d.engine.sync().unwrap();
        }
    }
    let s0 = snapshot(&devs[0].files);
    for (i, d) in devs.iter().enumerate().skip(1) {
        let si = snapshot(&d.files);
        assert_eq!(
            si.terms, s0.terms,
            "seed {seed}: terms differ on device {i}"
        );
        assert_eq!(
            si.pairs, s0.pairs,
            "seed {seed}: pairs differ on device {i}"
        );
        assert_eq!(
            si.accepted, s0.accepted,
            "seed {seed}: accepted differ on device {i}"
        );
        assert_eq!(
            si.entries, s0.entries,
            "seed {seed}: entries differ on device {i}"
        );
        assert_eq!(
            d.docs.0.lock().unwrap().items,
            devs[0].docs.0.lock().unwrap().items,
            "seed {seed}: modes differ on device {i}"
        );
    }
    let expected_uses: BTreeMap<String, u64> =
        exp.uses.into_iter().filter(|(_, v)| *v > 0).collect();
    let expected_pairs: BTreeMap<(String, String), (u64, u64)> = exp
        .pair_counts
        .into_iter()
        .filter(|(_, v)| *v != (0, 0))
        .collect();
    for (i, d) in devs.iter().enumerate() {
        assert_eq!(
            usage_sums(&d.files),
            expected_uses,
            "seed {seed}: usage sums on device {i}"
        );
        assert_eq!(
            pair_sums(&d.files),
            expected_pairs,
            "seed {seed}: pair counts on device {i}"
        );
        let st = d.engine.status().unwrap();
        assert_eq!(
            st.pending_push, 0,
            "seed {seed}: device {i} still has unpushed changes"
        );
        assert_eq!(
            st.pending_pull, 0,
            "seed {seed}: device {i} still has deferred records"
        );
    }
}

#[test]
fn random_ops_converge() {
    let seeds: u64 = std::env::var("SPEXT_SYNC_RANDOM_SEEDS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(12);
    let steps: usize = std::env::var("SPEXT_SYNC_RANDOM_STEPS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(250);
    let first: u64 = std::env::var("SPEXT_SYNC_RANDOM_FIRST")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1);
    for seed in first..first + seeds {
        run(seed, steps);
    }
}
