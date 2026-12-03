//! 导入导出：JSON（完整：词、来源、使用次数、改正对、次数、样例）或纯文本（一行一个）。
//!
//! 文本格式：
//!
//! ```text
//! # 注释
//! 会话
//! GPU 服务器
//! 绘画 -> 会话          （改正对：左边常被错识别成右边；也认 =>、→）
//! ```
//!
//! 导入是合并：已有的词不重复加，使用次数取较大值，改正对的次数累加。

use super::store::{Error, Result, Store};
use super::{PairSource, Source};
use serde::{Deserialize, Serialize};

pub const FORMAT_VERSION: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ExportTerm {
    pub term: String,
    #[serde(default = "default_source")]
    pub source: Source,
    #[serde(default)]
    pub uses: u64,
}

fn default_source() -> Source {
    Source::Import
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ExportPair {
    pub wrong: String,
    pub right: String,
    #[serde(default = "one")]
    pub count: u64,
    #[serde(default)]
    pub confirmed: bool,
    #[serde(default)]
    pub examples: Vec<String>,
    /// 被否定的次数（工作包 2）
    #[serde(default, skip_serializing_if = "is_zero")]
    pub rejected: u64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub disabled: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub counter_examples: Vec<String>,
}

fn is_zero(n: &u64) -> bool {
    *n == 0
}

fn one() -> u64 {
    1
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Export {
    #[serde(default)]
    pub version: u32,
    #[serde(default)]
    pub terms: Vec<ExportTerm>,
    #[serde(default)]
    pub corrections: Vec<ExportPair>,
}

/// 导入了多少。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct ImportSummary {
    pub terms: usize,
    pub corrections: usize,
    /// 不合法、跳过的行
    pub skipped: usize,
}

pub fn export(store: &Store) -> Result<Export> {
    Ok(Export {
        version: FORMAT_VERSION,
        terms: store
            .list_terms()?
            .into_iter()
            .map(|t| ExportTerm {
                term: t.term,
                source: t.source,
                uses: t.uses,
            })
            .collect(),
        corrections: store
            .list_pairs()?
            .into_iter()
            .map(|p| ExportPair {
                wrong: p.wrong,
                right: p.right,
                count: p.count,
                confirmed: p.confirmed,
                examples: p.examples,
                rejected: p.rejected,
                disabled: p.disabled,
                counter_examples: p.counter_examples,
            })
            .collect(),
    })
}

pub fn export_json(store: &Store) -> Result<String> {
    serde_json::to_string_pretty(&export(store)?).map_err(|_| Error::Invalid("encode"))
}

pub fn export_text(store: &Store) -> Result<String> {
    let e = export(store)?;
    let mut out = String::from("# SPEXT 个人词库\n");
    for t in e.terms {
        out.push_str(&t.term);
        out.push('\n');
    }
    if !e.corrections.is_empty() {
        out.push_str("\n# 改正对：左边常被错识别成右边\n");
        // 只有否定的改正对（次数 0）不写：文本格式表达不了「这一对是错的」
        for p in e.corrections.iter().filter(|p| p.count > 0) {
            out.push_str(&format!("{} -> {}\n", p.wrong, p.right));
        }
    }
    Ok(out)
}

fn import_parsed(store: &Store, e: Export) -> Result<ImportSummary> {
    let mut s = ImportSummary::default();
    for t in e.terms {
        // 导出文件里「从历史统计」的词导入后仍算导入（换了设备，不是这台的历史）
        let source = match t.source {
            Source::Manual => Source::Manual,
            _ => Source::Import,
        };
        match store.add_term(&t.term, source) {
            Ok(Some(id)) => {
                store.set_usage_at_least(&id, t.uses)?;
                s.terms += 1;
            }
            Ok(None) | Err(Error::Invalid(_)) => s.skipped += 1,
            Err(e) => return Err(e),
        }
    }
    for p in e.corrections {
        // 只有否定的改正对：不让对词进词库，次数保持 0
        let negative_only = p.count == 0 && p.rejected > 0;
        let added = if negative_only {
            store
                .learned_pair(&p.wrong, &p.right, false)
                .map(|id| id.unwrap_or_default())
        } else {
            let first = p.examples.first().map(String::as_str);
            store.add_pair(
                &p.wrong,
                &p.right,
                PairSource::Import,
                p.confirmed,
                p.count.max(1),
                first,
            )
        };
        match added {
            Ok(id) if id.is_empty() => s.skipped += 1,
            Ok(id) => {
                let skip = usize::from(!negative_only);
                for ex in p.examples.iter().skip(skip) {
                    store.add_example(&id, Some(ex), false)?;
                }
                for ex in &p.counter_examples {
                    store.add_example(&id, Some(ex), true)?;
                }
                store.bump_pair(&id, 0, p.rejected as i64)?;
                if p.disabled {
                    store.set_pair_disabled(&id, true)?;
                }
                s.corrections += 1;
            }
            Err(Error::Invalid(_)) => s.skipped += 1,
            Err(e) => return Err(e),
        }
    }
    Ok(s)
}

/// 导入：内容是 JSON 对象就按 JSON，否则按文本。
pub fn import(store: &Store, content: &str) -> Result<ImportSummary> {
    let trimmed = content.trim_start_matches('\u{feff}').trim();
    if trimmed.starts_with('{') {
        let e: Export = serde_json::from_str(trimmed).map_err(|_| Error::Invalid("bad_json"))?;
        return import_parsed(store, e);
    }
    let mut e = Export {
        version: FORMAT_VERSION,
        terms: Vec::new(),
        corrections: Vec::new(),
    };
    for line in trimmed.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let split = ["->", "=>", "→"]
            .iter()
            .find_map(|sep| line.split_once(sep));
        match split {
            Some((w, r)) => e.corrections.push(ExportPair {
                wrong: w.trim().into(),
                right: r.trim().into(),
                count: 1,
                confirmed: false,
                examples: Vec::new(),
                rejected: 0,
                disabled: false,
                counter_examples: Vec::new(),
            }),
            None => e.terms.push(ExportTerm {
                term: line.into(),
                source: Source::Import,
                uses: 0,
            }),
        }
    }
    import_parsed(store, e)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_round_trip() {
        let a = Store::open_in_memory().unwrap();
        let id = a.add_term("pgvector", Source::Manual).unwrap().unwrap();
        a.bump_usage(&[id], 1).unwrap();
        a.add_pair(
            "会画",
            "会话",
            PairSource::Manual,
            true,
            3,
            Some("这个会画太长了"),
        )
        .unwrap();
        let json = export_json(&a).unwrap();
        let b = Store::open_in_memory().unwrap();
        let s = import(&b, &json).unwrap();
        assert_eq!((s.terms, s.corrections, s.skipped), (2, 1, 0));
        let pairs = b.list_pairs().unwrap();
        assert_eq!(pairs[0].count, 3);
        assert!(pairs[0].confirmed);
        assert_eq!(pairs[0].examples, vec!["这个会画太长了"]);
        let pg = b
            .list_terms()
            .unwrap()
            .into_iter()
            .find(|t| t.term == "pgvector")
            .unwrap();
        assert_eq!((pg.source, pg.uses), (Source::Manual, 1));
        // 再导入一次：词不重复、使用次数不翻倍
        import(&b, &json).unwrap();
        assert_eq!(b.list_terms().unwrap().len(), 2);
    }

    #[test]
    fn rejections_and_negative_pairs_round_trip() {
        let a = Store::open_in_memory().unwrap();
        let id = a
            .add_pair(
                "登陆",
                "登录",
                PairSource::Manual,
                false,
                2,
                Some("登陆以后跳到首页"),
            )
            .unwrap();
        a.bump_pair(&id, 0, 1).unwrap();
        a.add_example(&id, Some("台风在广东登陆"), true).unwrap();
        let neg = a.learned_pair("会画", "会话", false).unwrap().unwrap();
        a.bump_pair(&neg, 0, 2).unwrap();
        a.set_pair_disabled(&neg, true).unwrap();
        let json = export_json(&a).unwrap();
        assert!(!export_text(&a).unwrap().contains("会画"));
        let b = Store::open_in_memory().unwrap();
        import(&b, &json).unwrap();
        let pairs = b.list_pairs().unwrap();
        let p = pairs.iter().find(|p| p.wrong == "登陆").unwrap();
        assert_eq!((p.count, p.rejected), (2, 1));
        assert_eq!(p.counter_examples, vec!["台风在广东登陆"]);
        let n = pairs.iter().find(|p| p.wrong == "会画").unwrap();
        assert_eq!((n.count, n.rejected, n.disabled), (0, 2, true));
        assert!(b.term_id("会话").unwrap().is_none());
    }

    #[test]
    fn plain_text_import() {
        let s = Store::open_in_memory().unwrap();
        let r = import(
            &s,
            "# 我的词\n会话\nGPU 服务器\n\n绘画 -> 会话\n电闹=>电脑\n来不急 → 来不及\n   \n",
        )
        .unwrap();
        assert_eq!((r.terms, r.corrections), (2, 3));
        let text = export_text(&s).unwrap();
        assert!(text.contains("GPU 服务器\n"));
        assert!(text.contains("电闹 -> 电脑\n"));
        assert!(matches!(
            import(&s, "{oops"),
            Err(Error::Invalid("bad_json"))
        ));
    }
}
