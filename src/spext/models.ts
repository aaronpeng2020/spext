// SPEXT 的模型推荐：面向中英混说用户，默认推荐 Qwen3-ASR。
//
// 上游的推荐来自 @handy-computer/models 的 catalog.recommend(languages)，只看语言、不看机器
// （见 src/lib/models/catalog.ts 的 picksFor）。说中文时它给的是 Qwen3-ASR 0.6B（推荐）、
// Fun-ASR Nano（更快）、Qwen3-ASR 1.7B（更准）。阶段 0 的中英混说评测
// （docs/phase0/asr-eval.md）里 1.7B 明显最准，但要 GPU 加速才够快，所以按机器改：
//
// - 有可用 GPU 加速（Apple Silicon 的 Metal、独立显卡；即 useMachineTier 的 "accelerated"）：
//   推荐 1.7B，0.6B 作为「更快」。
// - 没有 GPU 加速（或在设置里强制只用 CPU）：保持上游的结果，推荐 0.6B。
//
// 只在说的语言里有普通话（zh）时改，其他语言完全走上游。
import type { CatalogModel, MachineTier, picksFor } from "@/lib/models/catalog";

type Picks = ReturnType<typeof picksFor>;

export const QWEN3_ASR_LARGE = "Qwen3-ASR-1.7B";
export const QWEN3_ASR_SMALL = "Qwen3-ASR-0.6B";

/** 说的语言里有普通话。粤语（yue）走上游。 */
export const speaksMandarin = (languages: string[]) =>
  languages.some((l) => l === "zh" || l.startsWith("zh-"));

/** 在上游的推荐上按机器改成 SPEXT 的推荐。`offered` 是应用能下载的模型。 */
export const spextPicks = (
  picks: Picks,
  languages: string[],
  tier: MachineTier,
  offered: CatalogModel[],
): Picks => {
  if (!speaksMandarin(languages)) return picks;
  const large = offered.find((m) => m.id === QWEN3_ASR_LARGE);
  const small = offered.find((m) => m.id === QWEN3_ASR_SMALL);
  if (!large || !small) return picks;
  if (tier === "accelerated")
    return [
      { model: large, role: "pick" },
      { model: small, role: "faster" },
    ];
  // 没有 GPU：0.6B 当推荐，其余沿用上游（通常 Fun-ASR 更快、1.7B 更准）。
  const rest = picks.filter(
    (p) => p.model.id !== small.id && p.role !== "pick",
  );
  return [{ model: small, role: "pick" }, ...rest];
};
