// 自建识别翻译服务启用了没有，以及启用后哪些设置不用再显示（后端见 src-tauri/src/spext/gateway.rs）。
import { useEffect } from "react";
import { useSettings } from "@/hooks/useSettings";
import { useModesStore } from "@/spext/modes/modesStore";
import { usesOwnPrompt } from "@/spext/modes/ownPrompt";
import { useModelStore } from "@/stores/modelStore";
import { activeGateway, useAsrStore } from "./asrStore";

/** 启用了的自建服务。没启用是 `null`，设置还没读到是 `undefined`。 */
export const useGateway = () => {
  const settings = useAsrStore((s) => s.settings);
  const load = useAsrStore((s) => s.load);
  useEffect(() => {
    if (!settings) void load();
  }, [settings, load]);
  return settings ? activeGateway(settings) : undefined;
};

/**
 * 启用自建服务后，识别、校正、翻译都由它做，用不上的本地模型和 LLM 设置就不显示。
 * 下载过本地模型（线上失败时的后备）、配好了 LLM 或有模式用自己的提示词（要 LLM）的照常显示。
 */
export const useEngineSettings = () => {
  const gateway = useGateway();
  const hasLocalModel = useModelStore((s) =>
    s.models.some((m) => m.is_downloaded),
  );
  const { modes, loaded, llmReady, load } = useModesStore();
  useEffect(() => {
    if (!loaded) void load();
  }, [loaded, load]);
  const { settings } = useSettings();
  const ownPrompts = modes.some(
    (m) =>
      (m.enabled ?? true) &&
      usesOwnPrompt(
        m,
        settings?.post_process_prompts ?? [],
        settings?.post_process_selected_prompt_id,
      ),
  );
  return {
    gateway,
    showModels: !gateway || hasLocalModel,
    showLlm: !gateway || llmReady || ownPrompts,
  };
};
