//! 热词实验用：把一份历史（一行一句）统计、整理成词库，按应用的挑选规则列出前 N 个热词。
//!
//! `cargo run --release --example lexicon_hotwords --manifest-path crates/spext-core/Cargo.toml <历史.txt> <N>`
use spext_core::lexicon::{self, harvest, LexiconIndex, Snapshot, Store};

fn main() {
    let mut args = std::env::args().skip(1);
    let path = args.next().expect("history file");
    let n: usize = args.next().and_then(|v| v.parse().ok()).unwrap_or(20);
    let texts: Vec<String> = std::fs::read_to_string(path)
        .unwrap()
        .lines()
        .map(str::to_string)
        .filter(|l| !l.trim().is_empty())
        .collect();
    let store = Store::open_in_memory().unwrap();
    harvest::ingest(
        &store,
        &LexiconIndex::build(&Snapshot::default()),
        &texts,
        lexicon::now_ms(),
    )
    .unwrap();
    let added = harvest::promote(&store).unwrap();
    let idx = LexiconIndex::build(&store.snapshot().unwrap());
    eprintln!("{} 句历史，进词库 {added} 个词", texts.len());
    for w in idx.hotwords(n, lexicon::now_ms(), &[]) {
        println!("{w}");
    }
}
