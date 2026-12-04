//! 本地库接入的测试：真实的 spext.db（spext-core 的 Store 建）和 history.db（Handy 的表结构），
//! 用一个极简的「服务端」（每条记录留最新的一份、按序号拉）在两三台模拟设备之间传，验证每张表的合并规则。
//! 走 HTTP、加密的完整流程在 server/tests 里。

use rusqlite::{params, Connection};
use serde_json::Value;
use spext_core::lexicon::{store::Store, PairSource, Source};
use spext_sync::hooks;
use spext_sync::local::history::{HistoryAdapter, ENTRY, HANDY_SCHEMA_FOR_TESTS};
use spext_sync::local::lexicon::LexiconAdapter;
use spext_sync::local::{ApplyEffects, Enroll, Incoming, Loaded, LocalDb, Merge};
use std::collections::BTreeMap;
use tempfile::TempDir;

/// 极简服务端：每个 (coll, key) 留 (ver, dev) 最大的一份，更新就发新序号。
#[derive(Default)]
struct MiniServer {
    seq: u64,
    rows: BTreeMap<(String, String), (u64, Incoming)>,
}

impl MiniServer {
    fn push(&mut self, r: Incoming) {
        let k = (r.coll.clone(), r.key.clone());
        if let Some((_, old)) = self.rows.get(&k) {
            if (old.ver, old.dev.as_str()) >= (r.ver, r.dev.as_str()) {
                return;
            }
        }
        self.seq += 1;
        self.rows.insert(k, (self.seq, r));
    }
    fn pull(&self, after: u64) -> Vec<(u64, Incoming)> {
        let mut v: Vec<(u64, Incoming)> = self
            .rows
            .values()
            .filter(|(s, _)| *s > after)
            .cloned()
            .collect();
        v.sort_by_key(|(s, _)| *s);
        v
    }
}

struct Dev {
    _dir: TempDir,
    name: String,
    store: Store,
    hist: Connection,
    lex: LocalDb,
    his: LocalDb,
    cursor: u64,
    pending: Vec<Incoming>,
    fx: ApplyEffects,
}

const NOW: i64 = 1_760_000_000_000;

impl Dev {
    fn new(name: &str) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("spext.db")).unwrap();
        let hist = Connection::open(dir.path().join("history.db")).unwrap();
        hist.execute_batch(HANDY_SCHEMA_FOR_TESTS).unwrap();
        let mut lex =
            LocalDb::open(&dir.path().join("spext.db"), Box::new(LexiconAdapter)).unwrap();
        let mut his =
            LocalDb::open(&dir.path().join("history.db"), Box::new(HistoryAdapter)).unwrap();
        for db in [&mut lex, &mut his] {
            db.device = format!("{name:0>32}");
            db.enable("space", NOW, Enroll::Auto).unwrap();
        }
        Dev {
            _dir: dir,
            name: name.into(),
            store,
            hist,
            lex,
            his,
            cursor: 0,
            pending: vec![],
            fx: ApplyEffects::default(),
        }
    }

    fn dev(&self) -> String {
        format!("{:0>32}", self.name)
    }

    fn push(&mut self, server: &mut MiniServer) -> usize {
        let dev = self.dev();
        let mut n = 0;
        for db in [&self.lex, &self.his] {
            loop {
                let batch = db.dirty_batch(100, &[]).unwrap();
                if batch.is_empty() {
                    break;
                }
                for d in batch {
                    let Some(loaded) = db.load_for_push(&d).unwrap() else {
                        continue;
                    };
                    let ver = d
                        .ver
                        .max(db.meta(&d.coll, &d.key).unwrap().map_or(0, |m| m.ver));
                    let body = match loaded {
                        Loaded::Live(v) => Some(v),
                        _ => None,
                    };
                    let deleted = body.is_none();
                    server.push(Incoming {
                        coll: d.coll.clone(),
                        key: d.key.clone(),
                        ver,
                        dev: dev.clone(),
                        body,
                    });
                    db.mark_pushed(&d, ver, &dev, deleted).unwrap();
                    n += 1;
                }
            }
        }
        n
    }

    fn pull(&mut self, server: &MiniServer) -> Vec<Merge> {
        let mut records: Vec<Incoming> = std::mem::take(&mut self.pending);
        for (seq, r) in server.pull(self.cursor) {
            self.cursor = seq;
            records.push(r);
        }
        let mut out = vec![];
        for r in records {
            let db = if self.lex.handles(&r.coll) {
                &mut self.lex
            } else {
                &mut self.his
            };
            let m = db
                .merge_batch(std::slice::from_ref(&r), &mut self.fx)
                .unwrap()
                .remove(0);
            if m == Merge::Deferred {
                self.pending.push(r);
            }
            out.push(m);
        }
        out
    }

    fn sync(&mut self, server: &mut MiniServer) {
        self.pull(server);
        self.push(server);
        self.pull(server);
    }

    fn terms(&self) -> Vec<(String, String, bool)> {
        self.store
            .list_terms()
            .unwrap()
            .into_iter()
            .map(|t| (t.term, format!("{:?}", t.source), false))
            .collect()
    }

    fn uses(&self, term: &str) -> u64 {
        self.store
            .list_terms()
            .unwrap()
            .into_iter()
            .find(|t| t.term == term)
            .map_or(0, |t| t.uses)
    }

    fn pair(&self, wrong: &str) -> Option<spext_core::lexicon::store::PairRow> {
        self.store
            .list_pairs()
            .unwrap()
            .into_iter()
            .find(|p| p.wrong == wrong)
    }

    fn add_entry(&self, file: &str, ts: i64, text: &str) {
        self.hist
            .execute(
                "INSERT INTO transcription_history (file_name, timestamp, saved, title, transcription_text, post_processed_text)
                 VALUES (?1, ?2, 0, 'title', ?3, ?4)",
                params![file, ts, text, format!("{text}。")],
            )
            .unwrap();
        self.hist
            .execute(
                "INSERT OR REPLACE INTO spext_entry_modes (file_name, mode_id, mode_name) VALUES (?1, 'correct', '听写并校正')",
                [file],
            )
            .unwrap();
    }

    fn entries(&self) -> Vec<(String, bool, Option<String>, Option<String>)> {
        self.hist
            .prepare(
                "SELECT h.transcription_text, h.saved, m.mode_id, e.edited_text FROM transcription_history h
                 LEFT JOIN spext_entry_modes m ON m.file_name = h.file_name
                 LEFT JOIN spext_entry_edits e ON e.file_name = h.file_name AND e.deleted = 0
                 ORDER BY h.transcription_text",
            )
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get::<_, i64>(1)? != 0, r.get(2)?, r.get(3)?)))
            .unwrap()
            .collect::<rusqlite::Result<Vec<_>>>()
            .unwrap()
    }
}

#[test]
fn the_same_word_added_on_two_devices_becomes_one_term() {
    let mut s = MiniServer::default();
    let mut a = Dev::new("a");
    let mut b = Dev::new("b");
    a.store.add_term("会话", Source::Manual).unwrap();
    b.store.add_term("会话", Source::Correction).unwrap();
    b.store.add_term("SPEXT", Source::Manual).unwrap();
    a.sync(&mut s);
    b.sync(&mut s);
    a.sync(&mut s);
    assert_eq!(a.terms().len(), 2);
    assert_eq!(a.terms(), b.terms());
    // 后改的赢：b 后加，来源是「改正」
    assert!(a
        .terms()
        .iter()
        .any(|(t, src, _)| t == "会话" && src == "Correction"));
}

#[test]
fn usage_and_pair_counts_are_summed_per_device() {
    let mut s = MiniServer::default();
    let mut a = Dev::new("a");
    let mut b = Dev::new("b");
    let mut c = Dev::new("c");
    let id = a.store.add_term("会话", Source::Manual).unwrap().unwrap();
    a.sync(&mut s);
    b.sync(&mut s);
    c.sync(&mut s);
    let bid = b.store.term_id("会话").unwrap().unwrap();
    let cid = c.store.term_id("会话").unwrap().unwrap();
    for _ in 0..3 {
        a.store.bump_usage(std::slice::from_ref(&id), NOW).unwrap();
    }
    for _ in 0..2 {
        b.store.bump_usage(std::slice::from_ref(&bid), NOW).unwrap();
    }
    c.store.bump_usage(std::slice::from_ref(&cid), NOW).unwrap();
    // 同时改、乱序同步
    b.sync(&mut s);
    c.sync(&mut s);
    a.sync(&mut s);
    b.sync(&mut s);
    c.sync(&mut s);
    for d in [&a, &b, &c] {
        assert_eq!(d.uses("会话"), 6, "{}", d.name);
    }

    // 改正对：次数、否定次数按设备分别计
    let p = a
        .store
        .add_pair(
            "绘画",
            "会话",
            PairSource::Manual,
            false,
            2,
            Some("我们开个绘画"),
        )
        .unwrap();
    a.sync(&mut s);
    b.sync(&mut s);
    let bp = b.pair("绘画").unwrap();
    b.store.bump_pair(&bp.id, 1, 3).unwrap();
    a.store.bump_pair(&p, 1, 0).unwrap();
    a.sync(&mut s);
    b.sync(&mut s);
    a.sync(&mut s);
    c.sync(&mut s);
    for d in [&a, &b, &c] {
        let pr = d.pair("绘画").unwrap();
        assert_eq!((pr.count, pr.rejected), (4, 3), "{}", d.name);
        assert_eq!(pr.examples, vec!["我们开个绘画".to_string()], "{}", d.name);
    }
}

#[test]
fn deletes_propagate_and_deleted_history_terms_stay_deleted() {
    let mut s = MiniServer::default();
    let mut a = Dev::new("a");
    let mut b = Dev::new("b");
    let id = a.store.add_term("绘画", Source::History).unwrap().unwrap();
    a.sync(&mut s);
    b.sync(&mut s);
    assert_eq!(b.terms().len(), 1);
    a.store.delete_term(&id).unwrap();
    a.sync(&mut s);
    b.sync(&mut s);
    assert!(b.terms().is_empty());
    // b 的历史统计想再加回来：不加（删除标记同步过来了）
    assert_eq!(b.store.add_term("绘画", Source::History).unwrap(), None);
    // 从没见过这个词的 c 也一样
    let mut c = Dev::new("c");
    c.sync(&mut s);
    assert_eq!(c.store.add_term("绘画", Source::History).unwrap(), None);
    // 用户自己又加了：恢复，并传到别的设备
    b.store.add_term("绘画", Source::Manual).unwrap();
    b.sync(&mut s);
    a.sync(&mut s);
    assert_eq!(a.terms().len(), 1);
}

#[test]
fn renaming_a_term_moves_it_on_other_devices() {
    let mut s = MiniServer::default();
    let mut a = Dev::new("a");
    let mut b = Dev::new("b");
    let id = a.store.add_term("spex", Source::Manual).unwrap().unwrap();
    a.store.bump_usage(std::slice::from_ref(&id), NOW).unwrap();
    a.sync(&mut s);
    b.sync(&mut s);
    a.store.update_term(&id, "SPEXT").unwrap();
    a.sync(&mut s);
    b.sync(&mut s);
    let names: Vec<String> = b.terms().into_iter().map(|t| t.0).collect();
    assert_eq!(names, vec!["SPEXT".to_string()]);
    assert_eq!(b.uses("SPEXT"), 1);
}

#[test]
fn later_edit_wins_and_an_offline_edit_keeps_its_time() {
    let mut s = MiniServer::default();
    let mut a = Dev::new("a");
    let mut b = Dev::new("b");
    let p = a
        .store
        .add_pair("在线", "再现", PairSource::Manual, false, 1, None)
        .unwrap();
    a.sync(&mut s);
    b.sync(&mut s);
    let bp = b.pair("在线").unwrap().id;
    // a 离线时（时间早）禁用，b 之后（时间晚）确认；a 后同步
    a.lex.set_fake_now(Some(NOW + 1_000)).unwrap();
    b.lex.set_fake_now(Some(NOW + 2_000)).unwrap();
    a.store.set_pair_disabled(&p, true).unwrap();
    b.store.update_pair(&bp, "在线", "再现", true).unwrap();
    b.sync(&mut s);
    a.sync(&mut s);
    b.sync(&mut s);
    for d in [&a, &b] {
        let pr = d.pair("在线").unwrap();
        assert!(
            pr.confirmed && !pr.disabled,
            "{}: b 的改动更晚，整条以 b 为准",
            d.name
        );
    }
}

#[test]
fn a_fast_clock_cannot_win_after_others_have_seen_it() {
    let mut s = MiniServer::default();
    let mut a = Dev::new("a");
    let mut b = Dev::new("b");
    // a 的钟快了一年
    a.lex
        .set_fake_now(Some(NOW + 365 * 24 * 3600 * 1000))
        .unwrap();
    b.lex.set_fake_now(Some(NOW)).unwrap();
    let id = a.store.add_term("快钟", Source::Manual).unwrap().unwrap();
    a.sync(&mut s);
    b.sync(&mut s);
    // b 看到之后再删：b 的时钟被推到 a 的时间之后，删除赢
    let bid = b.store.term_id("快钟").unwrap().unwrap();
    b.store.delete_term(&bid).unwrap();
    b.sync(&mut s);
    a.sync(&mut s);
    assert!(a.terms().is_empty());
    let _ = id;
}

#[test]
fn examples_wait_for_their_pair() {
    let mut s = MiniServer::default();
    let mut a = Dev::new("a");
    let mut b = Dev::new("b");
    let p = a
        .store
        .add_pair(
            "记性",
            "机型",
            PairSource::Manual,
            false,
            1,
            Some("这个记性不错"),
        )
        .unwrap();
    a.push(&mut s);
    // 服务端把改正对挪到了最后（它被更新了，发了新序号）
    a.store.set_pair_disabled(&p, false).unwrap();
    a.store.update_pair(&p, "记性", "机型", true).unwrap();
    a.push(&mut s);
    let merges = b.pull(&s);
    assert!(merges.contains(&Merge::Deferred) || merges.iter().all(|m| *m == Merge::Applied));
    b.pull(&s);
    let pr = b.pair("记性").unwrap();
    assert_eq!(pr.examples, vec!["这个记性不错".to_string()]);
    assert!(b.pending.is_empty());
}

#[test]
fn accepted_suggestions_sync_but_a_local_clear_stays_local() {
    let mut s = MiniServer::default();
    let mut a = Dev::new("a");
    let mut b = Dev::new("b");
    a.store
        .add_accepted("明天见", "com.apple.Notes", NOW)
        .unwrap();
    a.store.add_accepted("谢谢你", "", NOW).unwrap();
    a.sync(&mut s);
    b.sync(&mut s);
    assert_eq!(b.store.count_accepted().unwrap(), 2);
    // b 上清除：只在 b
    b.store.clear_accepted().unwrap();
    b.sync(&mut s);
    a.sync(&mut s);
    assert_eq!(a.store.count_accepted().unwrap(), 2);
    assert_eq!(b.store.count_accepted().unwrap(), 0);
    // 换一台全新的设备从头拉：两条都在
    let mut c = Dev::new("c");
    c.sync(&mut s);
    assert_eq!(c.store.count_accepted().unwrap(), 2);
    // a 上清除并要求到处清除
    a.store.clear_accepted().unwrap();
    hooks::accepted_cleared(&a.lex.conn).unwrap();
    a.sync(&mut s);
    c.sync(&mut s);
    assert_eq!(c.store.count_accepted().unwrap(), 0);
}

#[test]
fn history_entries_sync_with_their_side_tables_and_edits() {
    let mut s = MiniServer::default();
    let mut a = Dev::new("a");
    let mut b = Dev::new("b");
    a.add_entry("handy-100.wav", 100, "第一句");
    a.add_entry("handy-101.wav", 101, "第二句");
    a.sync(&mut s);
    b.sync(&mut s);
    assert_eq!(a.entries(), b.entries());
    assert_eq!(b.entries()[0].2.as_deref(), Some("correct"));
    // b 收藏、a 改字：互不覆盖
    b.hist
        .execute(
            "UPDATE transcription_history SET saved = 1 WHERE transcription_text = '第一句'",
            [],
        )
        .unwrap();
    a.hist
        .execute(
            "INSERT INTO spext_entry_edits (file_name, id, edited_text, source, created_at, updated_at)
             VALUES ('handy-100.wav', 'x', '第一句（改）', 'history', 1, 1)",
            [],
        )
        .unwrap();
    b.sync(&mut s);
    a.sync(&mut s);
    b.sync(&mut s);
    assert_eq!(a.entries(), b.entries());
    assert!(a.entries()[0].1);
    assert_eq!(a.entries()[0].3.as_deref(), Some("第一句（改）"));
}

#[test]
fn retention_forgets_locally_and_user_deletes_propagate() {
    let mut s = MiniServer::default();
    let mut a = Dev::new("a");
    let mut b = Dev::new("b");
    a.add_entry("handy-100.wav", 100, "旧的");
    a.add_entry("handy-200.wav", 200, "要删的");
    a.sync(&mut s);
    b.sync(&mut s);
    // b 按保留期清理掉了「旧的」：a 不受影响
    b.hist
        .execute(
            "DELETE FROM transcription_history WHERE file_name = 'handy-100.wav'",
            [],
        )
        .unwrap();
    b.sync(&mut s);
    a.sync(&mut s);
    assert_eq!(a.entries().len(), 2);
    // a 之后改了「旧的」：b 不再拉回来
    a.hist
        .execute(
            "UPDATE transcription_history SET saved = 1 WHERE file_name = 'handy-100.wav'",
            [],
        )
        .unwrap();
    a.sync(&mut s);
    b.sync(&mut s);
    assert_eq!(b.entries().len(), 1);
    // a 上用户删了「要删的」：b 也删，并告诉应用删录音
    hooks::entry_deleted(&a.hist, "handy-200.wav").unwrap();
    a.hist
        .execute(
            "DELETE FROM transcription_history WHERE file_name = 'handy-200.wav'",
            [],
        )
        .unwrap();
    a.sync(&mut s);
    b.sync(&mut s);
    assert!(b.entries().is_empty());
    assert_eq!(b.fx.removed_files, vec!["handy-200.wav".to_string()]);
    // 全新的设备：拿到「旧的」，没有「要删的」
    let mut c = Dev::new("c");
    c.sync(&mut s);
    let texts: Vec<String> = c.entries().into_iter().map(|e| e.0).collect();
    assert_eq!(texts, vec!["旧的".to_string()]);
}

#[test]
fn a_user_delete_beats_a_concurrent_change_to_the_same_entry() {
    // 随机化测试找到的：a 删了一条，b 同时点了收藏（版本更新）。删除赢，新设备也看不到它。
    let mut s = MiniServer::default();
    let mut a = Dev::new("a");
    let mut b = Dev::new("b");
    a.add_entry("handy-100.wav", 100, "要删的");
    a.sync(&mut s);
    b.sync(&mut s);
    hooks::entry_deleted(&a.hist, "handy-100.wav").unwrap();
    a.hist
        .execute(
            "DELETE FROM transcription_history WHERE file_name = 'handy-100.wav'",
            [],
        )
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(3));
    b.hist
        .execute(
            "UPDATE transcription_history SET saved = 1 WHERE file_name = 'handy-100.wav'",
            [],
        )
        .unwrap();
    // 顺序两种都试：b 先推（a 收到更新的修改）
    b.sync(&mut s);
    a.sync(&mut s);
    b.sync(&mut s);
    assert!(a.entries().is_empty());
    assert!(b.entries().is_empty());
    let mut c = Dev::new("c");
    c.sync(&mut s);
    assert!(c.entries().is_empty(), "服务端最新的一份是删除标记");
}

#[test]
fn a_reused_file_name_gets_a_fresh_entry_and_no_stale_edit() {
    // 随机化测试找到的：删掉一条后同名的新条目不能接上旧条目的同步 id 和改后文本。
    let mut s = MiniServer::default();
    let mut a = Dev::new("a");
    let mut b = Dev::new("b");
    a.add_entry("handy-100.wav", 100, "第一条");
    a.hist
        .execute(
            "INSERT INTO spext_entry_edits (file_name, id, edited_text, source, created_at, updated_at)
             VALUES ('handy-100.wav', 'x', '旧的改后文本', 'history', 1, 1)",
            [],
        )
        .unwrap();
    a.sync(&mut s);
    b.sync(&mut s);
    hooks::entry_deleted(&a.hist, "handy-100.wav").unwrap();
    a.hist
        .execute(
            "DELETE FROM transcription_history WHERE file_name = 'handy-100.wav'",
            [],
        )
        .unwrap();
    a.add_entry("handy-100.wav", 101, "第二条");
    a.sync(&mut s);
    b.sync(&mut s);
    let want = vec![(
        "第二条".to_string(),
        false,
        Some("correct".to_string()),
        None,
    )];
    assert_eq!(a.entries(), want);
    assert_eq!(b.entries(), want);
}

#[test]
fn same_file_name_on_two_devices_does_not_collide() {
    let mut s = MiniServer::default();
    let mut a = Dev::new("a");
    let mut b = Dev::new("b");
    a.add_entry("handy-100.wav", 100, "a 说的");
    b.add_entry("handy-100.wav", 100, "b 说的");
    a.sync(&mut s);
    b.sync(&mut s);
    a.sync(&mut s);
    assert_eq!(a.entries().len(), 2);
    assert_eq!(a.entries(), b.entries());
}

#[test]
fn no_echo_and_nothing_recorded_while_disabled() {
    let mut s = MiniServer::default();
    let mut a = Dev::new("a");
    let mut b = Dev::new("b");
    a.store.add_term("回声", Source::Manual).unwrap();
    a.sync(&mut s);
    b.sync(&mut s);
    // b 合并进来的不会被当成本地改动再推
    assert_eq!(b.lex.dirty_count().unwrap(), 0);
    assert_eq!(b.push(&mut s), 0);
    b.lex.disable().unwrap();
    b.store.add_term("关着时加的", Source::Manual).unwrap();
    assert_eq!(b.lex.dirty_count().unwrap(), 0);
    // 再打开（同一个空间）不重新登记；换空间时才把没同步过的都登记上
    b.lex.enable("space", NOW, Enroll::Auto).unwrap();
    assert_eq!(b.lex.dirty_count().unwrap(), 0);
    b.lex.enable("space2", NOW, Enroll::Auto).unwrap();
    assert!(b.lex.dirty_count().unwrap() >= 2);
}

#[test]
fn existing_data_is_enrolled_with_its_own_times_and_kept_intact() {
    // 开同步之前就有的数据：不丢、全部登记，版本按自己的更新时间
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("spext.db")).unwrap();
    store.add_term("老词", Source::Manual).unwrap();
    store
        .add_pair("老错", "老对", PairSource::Manual, true, 3, Some("老例子"))
        .unwrap();
    let before = store.list_pairs().unwrap();
    let hist = Connection::open(dir.path().join("history.db")).unwrap();
    hist.execute_batch(HANDY_SCHEMA_FOR_TESTS).unwrap();
    hist.execute(
        "INSERT INTO transcription_history (file_name, timestamp, title, transcription_text) VALUES ('handy-5.wav', 5, 't', '老历史')",
        [],
    )
    .unwrap();
    let mut lex = LocalDb::open(&dir.path().join("spext.db"), Box::new(LexiconAdapter)).unwrap();
    let mut his = LocalDb::open(&dir.path().join("history.db"), Box::new(HistoryAdapter)).unwrap();
    // 只建表和触发器不登记
    assert_eq!(lex.dirty_count().unwrap(), 0);
    lex.enable("s", NOW, Enroll::Auto).unwrap();
    his.enable("s", NOW, Enroll::Auto).unwrap();
    // 词条 2（老词、老对）、改正对 1、次数 1、样例 1；历史 1
    assert_eq!(lex.dirty_count().unwrap(), 5);
    assert_eq!(his.dirty_count().unwrap(), 1);
    let d = his.dirty_batch(10, &[]).unwrap();
    assert_eq!(d[0].ver, 5 * 1000 * 65536);
    assert_eq!(d[0].coll, ENTRY);
    // 数据没变，版本号没动
    assert_eq!(store.list_pairs().unwrap(), before);
    let uv: i64 = hist
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap();
    assert_eq!(uv, 4, "Handy 的迁移版本号不能动");
    let uv: i64 = lex
        .conn
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap();
    assert_eq!(uv, 3, "spext.db 的迁移版本号不能动");
    // 读出来的内容
    let Loaded::Live(v) = his.adapter.load(&his.conn, ENTRY, &d[0].key).unwrap() else {
        panic!()
    };
    assert_eq!(v["transcription_text"], Value::from("老历史"));
}

#[test]
fn a_history_db_without_the_handy_table_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let r = LocalDb::open(&dir.path().join("history.db"), Box::new(HistoryAdapter));
    assert!(r.is_err());
    let r = LocalDb::open(&dir.path().join("spext.db"), Box::new(LexiconAdapter));
    assert!(r.is_err());
}

fn trigger_names(conn: &Connection) -> Vec<String> {
    conn.prepare("SELECT name FROM sqlite_master WHERE type = 'trigger' ORDER BY name")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<rusqlite::Result<Vec<_>>>()
        .unwrap()
}

#[test]
fn old_triggers_are_dropped_and_rebuilt_when_the_version_changes() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("spext.db");
    let store = Store::open(&path).unwrap();
    let lex = LocalDb::open(&path, Box::new(LexiconAdapter)).unwrap();
    let current = trigger_names(&lex.conn);
    assert!(current.len() > 5);
    // 模拟「老版本建的库」：多一个旧触发器、版本号是 0、甚至没有版本列
    lex.conn
        .execute_batch(
            "CREATE TABLE junk (x);
             CREATE TRIGGER spext_sync_old_thing AFTER INSERT ON lexicon BEGIN INSERT INTO junk VALUES (1); END;
             ALTER TABLE spext_sync_ctl DROP COLUMN triggers;",
        )
        .unwrap();
    drop(lex);
    let lex = LocalDb::open(&path, Box::new(LexiconAdapter)).unwrap();
    assert_eq!(
        trigger_names(&lex.conn),
        current,
        "旧的触发器删掉，按当前版本重建"
    );
    let v: i64 = lex
        .conn
        .query_row("SELECT triggers FROM spext_sync_ctl", [], |r| r.get(0))
        .unwrap();
    assert_eq!(v, i64::from(spext_sync::local::lexicon::TRIGGERS_VERSION));
    store.add_term("新词", Source::Manual).unwrap();
    let junk: i64 = lex
        .conn
        .query_row("SELECT COUNT(*) FROM junk", [], |r| r.get(0))
        .unwrap();
    assert_eq!(junk, 0);
    // 版本对得上时不动（再开一次不重建：触发器个数、版本都一样）
    drop(lex);
    let lex = LocalDb::open(&path, Box::new(LexiconAdapter)).unwrap();
    assert_eq!(trigger_names(&lex.conn), current);
}

#[test]
fn stopping_drops_the_triggers_and_rejoining_keeps_entry_ids() {
    let mut s = MiniServer::default();
    let mut a = Dev::new("a");
    let mut b = Dev::new("b");
    a.add_entry("handy-100.wav", 100, "留着的");
    a.add_entry("handy-200.wav", 200, "停着时清理的");
    a.store.add_term("老词", Source::Manual).unwrap();
    a.sync(&mut s);
    b.sync(&mut s);
    let rows_before = s.rows.len();
    // a 停止同步：触发器没了，之后写库什么都不记
    hooks::uninstall(&a.hist).unwrap();
    hooks::uninstall(&a.lex.conn).unwrap();
    assert!(trigger_names(&a.hist).is_empty());
    assert!(trigger_names(&a.lex.conn).is_empty());
    a.store.add_term("停着时加的", Source::Manual).unwrap();
    a.hist
        .execute(
            "DELETE FROM transcription_history WHERE file_name = 'handy-200.wav'",
            [],
        )
        .unwrap();
    hooks::entry_deleted(&a.hist, "handy-200.wav").unwrap();
    for conn in [&a.hist, &a.lex.conn] {
        let n: i64 = conn
            .query_row("SELECT COUNT(*) FROM spext_sync_dirty", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 0, "停着时什么都不记");
    }
    // 再加入同一个空间：触发器建回来，停着时清理掉的记成本机忘掉（不传播），停着时加的词推上去，
    // 历史条目还是原来的同步 id（服务端不多出重复的条目）
    a.lex.enable("space", NOW, Enroll::Auto).unwrap();
    a.his.enable("space", NOW, Enroll::Auto).unwrap();
    assert!(!trigger_names(&a.hist).is_empty());
    a.sync(&mut s);
    b.sync(&mut s);
    let terms: Vec<String> = b.terms().into_iter().map(|t| t.0).collect();
    assert!(terms.contains(&"停着时加的".to_string()));
    assert_eq!(b.entries().len(), 2, "本机忘掉的不传播");
    assert_eq!(
        s.rows.len(),
        rows_before + 1,
        "只多了新词（手动加的词没有使用次数）"
    );
    assert_eq!(a.entries().len(), 1);
    // 之后照常同步
    a.store.add_term("又开了", Source::Manual).unwrap();
    a.sync(&mut s);
    b.sync(&mut s);
    assert!(b.terms().iter().any(|t| t.0 == "又开了"));
}
