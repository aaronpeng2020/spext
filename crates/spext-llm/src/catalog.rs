//! 可下载的校正模型，和按硬件推荐。
//!
//! 模型是工作包 4 评测用的同一批文件：unsloth 量化的 Qwen3.5 Q4_K_M GGUF（Apache-2.0，基座是
//! `Qwen/Qwen3.5-4B` / `Qwen/Qwen3.5-2B`，同样 Apache-2.0）。版本、大小、sha256 都固定，
//! 下载完按 sha256 校验。

use serde::Serialize;

/// 一个可下载的校正模型。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct LlmModel {
    /// 设置里存的 id（`post_process_models["spext_local"]`）。
    pub id: &'static str,
    pub name: &'static str,
    /// Hugging Face 仓库、固定的提交、文件名（镜像地址按同样的格式拼）。
    pub repo: &'static str,
    pub revision: &'static str,
    pub filename: &'static str,
    pub size_bytes: u64,
    pub sha256: &'static str,
    /// 加载后（含 4096 上下文、计算缓冲）大约占的内存，实测见 docs/m1.md「工作包 7」。
    pub memory_mb: u64,
    pub license: &'static str,
}

impl LlmModel {
    pub fn huggingface_url(&self) -> String {
        format!(
            "https://huggingface.co/{}/resolve/{}/{}",
            self.repo, self.revision, self.filename
        )
    }
}

pub const QWEN35_4B: LlmModel = LlmModel {
    id: "qwen3.5-4b",
    name: "Qwen3.5 4B",
    repo: "unsloth/Qwen3.5-4B-GGUF",
    revision: "e87f176479d0855a907a41277aca2f8ee7a09523",
    filename: "Qwen3.5-4B-Q4_K_M.gguf",
    size_bytes: 2_740_937_888,
    sha256: "00fe7986ff5f6b463e62455821146049db6f9313603938a70800d1fb69ef11a4",
    // 实测 llama-server 的 RSS：加载完 2970 MB，跑完评测 3137 MB（M5 Max，-c 4096，docs/m1.md 工作包 7）
    memory_mb: 3_200,
    license: "Apache-2.0",
};

pub const QWEN35_2B: LlmModel = LlmModel {
    id: "qwen3.5-2b",
    name: "Qwen3.5 2B",
    repo: "unsloth/Qwen3.5-2B-GGUF",
    revision: "f6d5376be1edb4d416d56da11e5397a961aca8ae",
    filename: "Qwen3.5-2B-Q4_K_M.gguf",
    size_bytes: 1_280_835_840,
    sha256: "aaf42c8b7c3cab2bf3d69c355048d4a0ee9973d48f16c731c0520ee914699223",
    // 实测 llama-server 的 RSS：加载完 1508 MB（同上），跑久了按 4B 的比例多算 150 MB
    memory_mb: 1_700,
    license: "Apache-2.0",
};

/// 按推荐顺序（效果好的在前）。
pub const MODELS: &[LlmModel] = &[QWEN35_4B, QWEN35_2B];

pub fn find(id: &str) -> Option<&'static LlmModel> {
    MODELS.iter().find(|m| m.id == id)
}

// ---------------------------------------------------------------------------
// 联想补全的续写模型（M3 工作包 1）
// ---------------------------------------------------------------------------

/// 联想用的基座模型 Qwen3.5-2B-Base（不是指令模型：续写要的是「接着往下写」）。阶段 0 评测用的同一个文件
/// （mradermacher 转的 GGUF，Apache-2.0，基座 `Qwen/Qwen3.5-2B-Base` 同样 Apache-2.0）。
pub const QWEN35_2B_BASE: LlmModel = LlmModel {
    id: "qwen3.5-2b-base",
    name: "Qwen3.5 2B Base",
    repo: "mradermacher/Qwen3.5-2B-Base-GGUF",
    revision: "85875686059c8887714b9cfbe4f091efc5484a2d",
    filename: "Qwen3.5-2B-Base.Q4_K_M.gguf",
    size_bytes: 1_274_396_800,
    sha256: "1c42c644e4018f02ddf736e08426aa4597ba76f9de2aa649ef4cd669231743d3",
    // 实测见 docs/m3.md「内存」
    memory_mb: 1_700,
    license: "Apache-2.0",
};

/// 没有 GPU 加速的机器用的小模型 Qwen3.5-0.8B-Base（Q8_0：0.8B 的 Q4 质量掉得多，阶段 0 用的也是 Q8）。
pub const QWEN35_08B_BASE: LlmModel = LlmModel {
    id: "qwen3.5-0.8b-base",
    name: "Qwen3.5 0.8B Base",
    repo: "mradermacher/Qwen3.5-0.8B-Base-GGUF",
    revision: "d98ffedc21f95bcd34909d356dffa47cffcd0066",
    filename: "Qwen3.5-0.8B-Base.Q8_0.gguf",
    size_bytes: 811_843_712,
    sha256: "7dabaedd7464a3b7f39ac969c25f8c1f15f7cad2d464929ea2e235c90f4aac42",
    memory_mb: 1_100,
    license: "Apache-2.0",
};

/// 续写模型，按推荐顺序。
pub const COMPLETION_MODELS: &[LlmModel] = &[QWEN35_2B_BASE, QWEN35_08B_BASE];

pub fn find_completion(id: &str) -> Option<&'static LlmModel> {
    COMPLETION_MODELS.iter().find(|m| m.id == id)
}

/// 续写模型的推荐理由。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CompletionReason {
    /// 有 GPU 加速、内存够：2B。
    GpuAndMemory,
    /// 没有 GPU 加速：0.8B（阶段 0 推算：纯 CPU 时 2B 在长文里第一次停顿要 2.4 秒）。
    NoGpu,
    /// 有 GPU，但内存放不下其他模型 + 2B：0.8B。
    Memory,
    /// 连 0.8B 都放不下：不推荐。
    NotEnoughMemory,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct CompletionRecommendation {
    pub model_id: Option<&'static str>,
    pub reason: CompletionReason,
}

/// 续写模型的推荐。`other_mb` 是同时在内存里的其他模型（识别模型 + 本机内置的校正模型，没用就是 0）。
/// 预算和校正模型一样是物理内存的 60%（[`model_budget_mb`]）。
pub fn recommend_completion(
    total_memory_mb: u64,
    gpu: bool,
    other_mb: u64,
) -> CompletionRecommendation {
    let budget = model_budget_mb(total_memory_mb);
    let fits = |m: &LlmModel| other_mb + m.memory_mb <= budget;
    let (model_id, reason) = if gpu && fits(&QWEN35_2B_BASE) {
        (Some(QWEN35_2B_BASE.id), CompletionReason::GpuAndMemory)
    } else if fits(&QWEN35_08B_BASE) {
        let r = if gpu {
            CompletionReason::Memory
        } else {
            CompletionReason::NoGpu
        };
        (Some(QWEN35_08B_BASE.id), r)
    } else {
        (None, CompletionReason::NotEnoughMemory)
    };
    CompletionRecommendation { model_id, reason }
}

/// 推荐时看的硬件情况。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hardware {
    /// 物理内存（MB）。
    pub total_memory_mb: u64,
    /// 有没有 GPU 加速（Apple 芯片的 Metal、Windows 的 Vulkan 设备），且用户没有强制只用 CPU。
    pub gpu: bool,
    /// 识别模型加载后大约占的内存（MB）。两个模型会同时在内存里。
    pub asr_memory_mb: u64,
}

/// 推荐的理由（前端按代码翻译）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    /// 有 GPU 加速、内存够：4B。
    GpuAndMemory,
    /// 没有 GPU 加速：2B（4B 在纯 CPU 上容易超过 1.5 秒的时间预算）。
    NoGpu,
    /// 有 GPU，但内存放不下识别模型 + 4B：2B。
    MemoryFor4b,
    /// 内存连识别模型 + 2B 都放不下：不推荐。
    NotEnoughMemory,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Recommendation {
    /// 推荐的模型；`None` 是不推荐下载。
    pub model_id: Option<&'static str>,
    pub reason: Reason,
    /// 留给模型（识别 + 校正）的内存（MB），见 [`model_budget_mb`]。
    pub budget_mb: u64,
}

/// 留给模型的内存：物理内存的 60%，其余给系统、浏览器和其他应用。
/// 16 GB 的机器能放下 Qwen3-ASR 1.7B + 4B；8 GB 的能放下 1.7B + 2B；4 GB 的都放不下。
pub fn model_budget_mb(total_memory_mb: u64) -> u64 {
    total_memory_mb * 60 / 100
}

/// 这台机器的内存能不能同时放下识别模型和 `model`。
pub fn fits(model: &LlmModel, hw: &Hardware) -> bool {
    hw.asr_memory_mb + model.memory_mb <= model_budget_mb(hw.total_memory_mb)
}

/// 按硬件推荐：有 GPU 加速且内存够用 4B，否则 2B，连 2B 都放不下就不推荐。
pub fn recommend(hw: &Hardware) -> Recommendation {
    let budget_mb = model_budget_mb(hw.total_memory_mb);
    let (model_id, reason) = if hw.gpu && fits(&QWEN35_4B, hw) {
        (Some(QWEN35_4B.id), Reason::GpuAndMemory)
    } else if fits(&QWEN35_2B, hw) {
        let reason = if hw.gpu {
            Reason::MemoryFor4b
        } else {
            Reason::NoGpu
        };
        (Some(QWEN35_2B.id), reason)
    } else {
        (None, Reason::NotEnoughMemory)
    };
    Recommendation {
        model_id,
        reason,
        budget_mb,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ASR_17B: u64 = 2_600;
    const ASR_06B: u64 = 1_300;

    fn hw(gb: u64, gpu: bool, asr: u64) -> Hardware {
        Hardware {
            total_memory_mb: gb * 1024,
            gpu,
            asr_memory_mb: asr,
        }
    }

    #[test]
    fn gpu_with_plenty_of_memory_gets_4b() {
        let r = recommend(&hw(16, true, ASR_17B));
        assert_eq!(r.model_id, Some("qwen3.5-4b"));
        assert_eq!(r.reason, Reason::GpuAndMemory);
    }

    #[test]
    fn no_gpu_gets_2b_even_with_memory() {
        let r = recommend(&hw(32, false, ASR_06B));
        assert_eq!(r.model_id, Some("qwen3.5-2b"));
        assert_eq!(r.reason, Reason::NoGpu);
    }

    #[test]
    fn eight_gb_mac_gets_2b_next_to_the_big_asr_model() {
        let r = recommend(&hw(8, true, ASR_17B));
        assert_eq!(r.model_id, Some("qwen3.5-2b"));
        assert_eq!(r.reason, Reason::MemoryFor4b);
    }

    #[test]
    fn too_little_memory_recommends_nothing() {
        let r = recommend(&hw(4, true, ASR_06B));
        assert_eq!(r.model_id, None);
        assert_eq!(r.reason, Reason::NotEnoughMemory);
        assert_eq!(r.budget_mb, 4 * 1024 * 60 / 100);
    }

    #[test]
    fn the_asr_model_counts() {
        // 6 GB：配 0.6B 放得下 2B，配 1.7B 就放不下
        assert_eq!(
            recommend(&hw(6, true, ASR_06B)).model_id,
            Some("qwen3.5-2b")
        );
        assert_eq!(recommend(&hw(6, true, ASR_17B)).model_id, None);
    }

    #[test]
    fn completion_model_follows_gpu_and_memory() {
        // 16 GB、有 GPU、识别 1.7B + 校正 4B：2B
        let r = recommend_completion(16 * 1024, true, ASR_17B + QWEN35_4B.memory_mb);
        assert_eq!(r.model_id, Some("qwen3.5-2b-base"));
        assert_eq!(r.reason, CompletionReason::GpuAndMemory);
        // 没 GPU：0.8B
        let r = recommend_completion(32 * 1024, false, 0);
        assert_eq!(r.model_id, Some("qwen3.5-0.8b-base"));
        assert_eq!(r.reason, CompletionReason::NoGpu);
        // 8 GB、识别 1.7B + 校正 2B（4.3 GB，预算 4.8 GB）：只放得下……都放不下
        let r = recommend_completion(8 * 1024, true, ASR_17B + QWEN35_2B.memory_mb);
        assert_eq!(r.model_id, None);
        // 8 GB、只开识别 1.7B：2B 放不下（2.6 + 1.7 = 4.3 ≤ 4.8，放得下）
        let r = recommend_completion(8 * 1024, true, ASR_17B);
        assert_eq!(r.model_id, Some("qwen3.5-2b-base"));
        // 8 GB、识别 1.7B + 一个 1 GB 的别的模型：0.8B
        let r = recommend_completion(8 * 1024, true, ASR_17B + 1_000);
        assert_eq!(r.model_id, Some("qwen3.5-0.8b-base"));
        assert_eq!(r.reason, CompletionReason::Memory);
    }

    #[test]
    fn catalog_entries_are_pinned() {
        for m in COMPLETION_MODELS {
            assert_eq!(m.revision.len(), 40, "{} revision", m.id);
            assert_eq!(m.sha256.len(), 64, "{} sha256", m.id);
            assert_eq!(find_completion(m.id), Some(m));
            assert!(
                find(m.id).is_none(),
                "completion models are not correction models"
            );
        }
        for m in MODELS {
            assert_eq!(m.revision.len(), 40, "{} revision", m.id);
            assert_eq!(m.sha256.len(), 64, "{} sha256", m.id);
            assert!(m.filename.ends_with(".gguf"));
            assert!(m
                .huggingface_url()
                .starts_with("https://huggingface.co/unsloth/"));
            assert_eq!(find(m.id), Some(m));
        }
        assert!(find("nope").is_none());
    }
}
