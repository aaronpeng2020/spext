//! 联想补全的个人化检索有多快：几万条历史时，建索引和每次查询各要多久，以及大语料下还能不能找对。
//!
//! 运行：`cargo run --release --example autocomplete_bench --manifest-path crates/spext-core/Cargo.toml [条数]`
//!
//! 历史用裁过的 jieba 词典里的词随机拼成的句子（固定种子，可复现），每条 1～3 句、每句 8～30 个字，
//! 混进阶段 0 的 6 条虚构历史。查询用阶段 0 的 10 条个人化前文和几条普通前文。
//! 拼出来的句子不通顺，只用来量速度和「大语料里会不会被不相关的句子挤掉」，不代表真实用户的检索质量。

use spext_core::autocomplete::retrieve::Retriever;
use std::time::{Duration, Instant};

const HISTORY: &[&str] = &[
    "SPEXT 的语音识别默认用 Qwen3-ASR，SenseVoice 做备选",
    "周会改到周四上午十点，在飞书上开",
    "TestFlight 的包我今晚传上去",
    "灰字联想的延迟要压到 300 毫秒以内",
    "桌面端还是 fork Handy，Rust 后端改起来方便",
    "Qwen3-ASR 1.7B 的评测跑完了，MER 6.9%，比 SenseVoice 好不少",
];
const TERMS: &[&str] = &[
    "SPEXT",
    "Qwen3-ASR",
    "SenseVoice",
    "Handy",
    "TestFlight",
    "飞书",
    "灰字联想",
];
const PERSONAL: &[(&str, &str)] = &[
    ("我们语音识别的默认模型准备用", "Qwen3-ASR"),
    ("明天的周会还是在", "飞书"),
    ("今晚我把新版本的包传到", "TestFlight"),
    ("联想补全的延迟目标是", "300"),
    ("桌面端准备直接 fork", "Handy"),
    ("评测结果出来了，1.7B 的 MER 是", "6.9"),
    ("周会改到了周四", "十点"),
    ("中文识别比 SenseVoice", "SenseVoice"),
];
const PLAIN: &[&str] = &[
    "周末要不要一起去爬山？我看天气预报说周六",
    "附件是本月的工作总结，请您",
    "部署前先执行 npm run build，然后把 dist 目录",
    "希望能在设置页面增加一个选项，让用户",
];

struct Lcg(u64);
impl Lcg {
    fn next(&mut self) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 33) as usize
    }
}

fn main() {
    let n: usize = std::env::args()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(50_000);
    let data = include_str!("../data/jieba-dict-f5.txt");
    let pool: Vec<&str> = data
        .lines()
        .filter_map(|l| {
            let mut it = l.split(' ');
            let w = it.next()?;
            let f: u32 = it.next()?.parse().ok()?;
            (f >= 20 && (1..=4).contains(&w.chars().count())).then_some(w)
        })
        .collect();
    let mut rng = Lcg(42);
    let punct = ["，", "。", "！", "？"];
    let mut entries = Vec::with_capacity(n);
    for _ in 0..n {
        let mut e = String::new();
        for _ in 0..1 + rng.next() % 3 {
            let target = 8 + rng.next() % 23;
            let mut s = String::new();
            while s.chars().count() < target {
                s.push_str(pool[rng.next() % pool.len()]);
            }
            e.push_str(&s);
            e.push_str(punct[rng.next() % punct.len()]);
        }
        entries.push(e);
    }
    // 个人历史放在随机位置
    for (k, h) in HISTORY.iter().enumerate() {
        let at = (k + 1) * n / (HISTORY.len() + 1);
        entries.insert(at, h.to_string());
    }

    let t = Instant::now();
    let mut r = Retriever::new();
    r.set_terms(TERMS.iter().map(|s| s.to_string()).collect());
    for e in &entries {
        r.add_entry(e);
    }
    let build = t.elapsed();
    let chars: usize = entries.iter().map(|e| e.chars().count()).sum();
    println!(
        "历史 {} 条（{} 字），索引里 {} 句，建索引 {:.0} 毫秒",
        entries.len(),
        chars,
        r.len(),
        build.as_secs_f64() * 1000.0
    );

    let t = Instant::now();
    let mut extra = Retriever::new();
    for e in entries.iter().take(1000) {
        extra.add_entry(e);
    }
    println!(
        "增量加一条：{:.1} 微秒",
        t.elapsed().as_secs_f64() * 1e6 / 1000.0
    );

    let mut times: Vec<Duration> = Vec::new();
    // 第一次查询会加载 jieba 词典（建索引时已经加载过，这里只是保险）
    let _ = r.query("预热", "");
    let mut hits = 0;
    let rounds = 50;
    for round in 0..rounds {
        for (before, expect) in PERSONAL {
            let t = Instant::now();
            let p = r.query(before, "");
            times.push(t.elapsed());
            if round == 0 {
                let ok = p.history.iter().any(|h| h.contains(expect))
                    || p.terms.iter().any(|t| t.contains(expect));
                hits += ok as usize;
                println!(
                    "  {before} → {:?} {:?}{}",
                    p.history,
                    p.terms,
                    if ok { " ✓" } else { "" }
                );
            }
        }
        for before in PLAIN {
            let t = Instant::now();
            let p = r.query(before, "");
            times.push(t.elapsed());
            if round == 0 {
                println!("  {before} → {:?} {:?}", p.history, p.terms);
            }
        }
    }
    times.sort();
    let pct = |p: f64| times[((times.len() - 1) as f64 * p) as usize].as_secs_f64() * 1e6;
    println!(
        "查询 {} 次：中位数 {:.0} 微秒，p90 {:.0}，p99 {:.0}，最大 {:.0}；个人化前文找到期望内容 {}/{}",
        times.len(),
        pct(0.5),
        pct(0.9),
        pct(0.99),
        pct(1.0),
        hits,
        PERSONAL.len()
    );
}
