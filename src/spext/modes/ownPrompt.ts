import type { LLMPrompt, Mode } from "@/bindings";

/** SPEXT 自带的校正提示词，和后端 defaults::CORRECT_PROMPT_ID 一致。 */
const CORRECT_PROMPT_ID = "spext_correct_zh";

/** 模式的后处理用的是用户自己的提示词：自建识别翻译服务做不了，要 LLM。 */
export const usesOwnPrompt = (
  mode: Mode,
  prompts: LLMPrompt[],
  selectedPromptId: string | null | undefined,
) => {
  if (!mode.post_process || mode.target_language) return false;
  const chosen = prompts.some((p) => p.id === mode.prompt_id)
    ? mode.prompt_id
    : selectedPromptId;
  return chosen !== CORRECT_PROMPT_ID;
};
