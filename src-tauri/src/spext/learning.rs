//! 从用户的修改里学习，接进桌面端（M2 工作包 2）。逻辑在 `spext_core::lexicon::learn`，这里只是：
//! 看开关、在 `spext.db` 上执行、重建索引、记日志。三个入口都走 [`learn`]：历史面板里编辑
//! （`entries::save_history_edit`）、「修正上一句」（`fix`）、「粘贴原文」（`undo`）。
//!
//! 每条历史学到了什么按录音文件名记账，同一条再改会先撤回上次的（[`forget`]）。

use log::{info, warn};
use serde::Serialize;
use specta::Type;
use spext_core::lexicon::learn;
use tauri::AppHandle;

/// 这次学到了什么（界面上提示用）。
#[derive(Serialize, Debug, Clone, Default, PartialEq, Eq, Type)]
pub struct Learned {
    /// 记了一次「错 → 对」的
    pub learned: Vec<(String, String)>,
    /// 否定了一次「错 → 对」的
    pub rejected: Vec<(String, String)>,
    /// 整体上是什么修改：`unchanged` / `punctuation_only` / `rewrite` / `edited`；没学（开关关着）为空
    pub outcome: Option<String>,
}

/// 用户把一条历史（`file_name`）的输出 `output` 改成了 `user`（`rules` 是原文）。
pub fn learn(app: &AppHandle, file_name: &str, rules: &str, output: &str, user: &str) -> Learned {
    if !super::lexicon::current_settings().learn_from_edits {
        return Learned::default();
    }
    // 翻译过的（M4）：改的是译文，和识别、校正的错字无关，不学
    if super::translate::was_translated(app, file_name) {
        return Learned::default();
    }
    let result = super::lexicon::with_store(|s| {
        let analysis = learn::analyze_in(s, rules, output, user)?;
        let report = learn::apply(s, file_name, &analysis)?;
        Ok((analysis.outcome, report))
    });
    let (outcome, report) = match result {
        Ok(r) => r,
        Err(e) => {
            warn!("Learning from an edit failed: {e}");
            return Learned::default();
        }
    };
    if !report.learned.is_empty() || !report.rejected.is_empty() {
        info!(
            "Learned from an edit: {} correction(s), {} rejection(s)",
            report.learned.len(),
            report.rejected.len()
        );
        super::lexicon::changed();
    }
    Learned {
        learned: report.learned,
        rejected: report.rejected,
        outcome: Some(outcome.code().to_string()),
    }
}

/// 撤回从这条历史学到的一切。
pub fn forget(file_name: &str) {
    match super::lexicon::with_store(|s| learn::forget(s, file_name)) {
        Ok(()) => super::lexicon::changed(),
        Err(e) => warn!("Forgetting an edit failed: {e}"),
    }
}
