//! 调试用：统计一份模拟历史（JSON 里的 `history`），列出每个候选进没进词库、为什么。
//!
//! `cargo run --release --example harvest_explain --manifest-path crates/spext-core/Cargo.toml eval/correction/lexicon_base.json`
use spext_core::lexicon::{harvest, LexiconIndex, Snapshot, Store};

fn main() {
    let path = std::env::args()
        .nth(1)
        .expect("path to a JSON with history");
    let v: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let texts: Vec<String> = v["history"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|t| t.as_str().map(String::from))
        .collect();
    let store = Store::open_in_memory().unwrap();
    harvest::ingest(
        &store,
        &LexiconIndex::build(&Snapshot::default()),
        &texts,
        0,
    )
    .unwrap();
    let mut rows = harvest::explain(&store).unwrap();
    rows.sort_by(|a, b| format!("{:?}", a.1).cmp(&format!("{:?}", b.1)));
    for (term, verdict) in rows {
        if !matches!(verdict, Err(harvest::Skip::TooRare)) {
            println!("{term}\t{verdict:?}");
        }
    }
    harvest::promote(&store).unwrap();
    let terms: Vec<String> = store
        .list_terms()
        .unwrap()
        .into_iter()
        .map(|t| format!("{}({})", t.term, t.uses))
        .collect();
    println!("进词库 {} 个：{}", terms.len(), terms.join(" "));
}
