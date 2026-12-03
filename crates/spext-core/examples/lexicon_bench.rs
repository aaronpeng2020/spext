//! 候选查找的速度：几千词的词库上，一句话的候选查找、直接替换、热词挑选各要多久。
//!
//! 运行：`cargo run --release --example lexicon_bench --manifest-path crates/spext-core/Cargo.toml [词数]`
//!
//! 词库用裁过的 jieba 词典里的 2～4 字词（按固定步长取，可复现）加一些英文词，模拟一个用了很久的用户。
//! 使用次数按齐普夫分布（第 k 个词用过约 200/k 次，至少 2 次），和真实用户一样大多数词只用过几次。
//! 词是随机取的，和句子没有关系，所以除了几个特意放进去的词，找到的候选都是误报。

const TOPIC: &str = "显存 内存 杀掉 重启 预发 灰度 缓存 索引 日志 接口 文档 权限 进度 方案";

use spext_core::lexicon::{dict, harvest, LexiconIndex, Snapshot, Source, TermInfo};
use std::time::Instant;

const SENTENCES: &[&str] = &[
    "这个会画的上下文太长了要开个新会话",
    "先把代码不输到测试环境然后跑一下 unit test 看看 CI 过没过",
    "模型的推力速度还行但是精度不够我们换个 GPU 夫务器试试",
    "明天开周会你记得带电闹，还有那个 pgvector 的 migration 也要讲一下",
    "这个需求下周一定要上线不然就来不急了",
    "嗯那个我们周三，不对，周四下午开会讨论一下向量数据库的选型",
];

fn main() {
    let n: usize = std::env::args()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(5000);

    let t = Instant::now();
    let d = dict::get();
    let load = t.elapsed();
    let t = Instant::now();
    let _ = d.common_homophone("电闹");
    let homophone_index = t.elapsed();

    // 词典里 2～4 字、词频 ≥ 50 的词，等间隔取 n 个
    let data = include_str!("../data/jieba-dict-f5.txt");
    let pool: Vec<&str> = data
        .lines()
        .filter_map(|l| {
            let mut it = l.split(' ');
            let w = it.next()?;
            let f: u32 = it.next()?.parse().ok()?;
            ((2..=4).contains(&w.chars().count()) && f >= 50).then_some(w)
        })
        .collect();
    let step = (pool.len() / n.max(1)).max(1);
    let mut terms: Vec<TermInfo> = pool
        .iter()
        .step_by(step)
        .take(n.saturating_sub(50))
        .enumerate()
        .map(|(i, w)| TermInfo {
            id: format!("t{i}"),
            term: w.to_string(),
            source: Source::History,
            weight: 1.0,
            uses: (200 / (i + 1)).max(2) as u64,
            last_used_at: None,
            created_at: 0,
        })
        .collect();
    for (i, w) in [
        "会话",
        "部署",
        "推理",
        "电脑",
        "来不及",
        "GPU 服务器",
        "pgvector",
        "向量数据库",
    ]
    .iter()
    .chain(["CI", "unit test", "migration", "Kafka", "Tauri"].iter())
    .enumerate()
    {
        terms.push(TermInfo {
            id: format!("k{i}"),
            term: w.to_string(),
            source: Source::Manual,
            weight: 2.0,
            uses: 20,
            last_used_at: None,
            created_at: 0,
        });
    }
    // 话题词：模拟历史统计的中间结果（取词典里 2000 个不太常用的词）
    let topic: Vec<String> = TOPIC.split_whitespace().map(String::from).collect();
    let snapshot = Snapshot {
        terms,
        pairs: Vec::new(),
        topic,
    };

    let t = Instant::now();
    let idx = LexiconIndex::build(&snapshot);
    let build = t.elapsed();

    // 预热一轮
    for s in SENTENCES {
        let _ = idx.candidates(s, 5);
    }
    let rounds = 200;
    let mut per: Vec<f64> = Vec::new();
    for s in SENTENCES {
        let t = Instant::now();
        for _ in 0..rounds {
            std::hint::black_box(idx.candidates(s, 5));
        }
        per.push(t.elapsed().as_secs_f64() * 1000.0 / rounds as f64);
    }
    let t = Instant::now();
    for _ in 0..rounds {
        for s in SENTENCES {
            std::hint::black_box(idx.apply_replacements(s));
        }
    }
    let replace = t.elapsed().as_secs_f64() * 1000.0 / (rounds * SENTENCES.len()) as f64;
    let t = Instant::now();
    for _ in 0..rounds {
        std::hint::black_box(idx.hotwords(40, 0, &[]));
    }
    let hot = t.elapsed().as_secs_f64() * 1000.0 / rounds as f64;
    let t = Instant::now();
    for s in SENTENCES {
        std::hint::black_box(harvest::extract(s));
    }
    let extract = t.elapsed().as_secs_f64() * 1000.0 / SENTENCES.len() as f64;

    println!("词库 {} 个词", idx.term_count());
    println!(
        "载入词典 {:.1} ms，同音常用词索引 {:.1} ms，建索引 {:.1} ms",
        load.as_secs_f64() * 1000.0,
        homophone_index.as_secs_f64() * 1000.0,
        build.as_secs_f64() * 1000.0
    );
    for (s, ms) in SENTENCES.iter().zip(&per) {
        let c = idx.candidates(s, 5);
        println!(
            "{:>7.3} ms  {}  → {:?}",
            ms,
            s,
            c.iter()
                .map(|c| format!("{}→{}", c.original, c.suggestion))
                .collect::<Vec<_>>()
        );
    }
    let mut sorted = per.clone();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());
    println!(
        "候选查找：每句平均 {:.3} ms，最慢 {:.3} ms",
        per.iter().sum::<f64>() / per.len() as f64,
        sorted[sorted.len() - 1]
    );
    println!("直接替换：每句 {replace:.3} ms；挑 40 个热词：{hot:.3} ms；从一句话抽词（分词）：{extract:.3} ms");
}
