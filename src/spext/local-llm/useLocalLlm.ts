// 本机内置 LLM 的状态和操作（后端见 src-tauri/src/spext/local_llm.rs）。
// 下载进度沿用 Handy 模型下载的事件（model-download-progress 等），从模型的 store 里读。
import { useCallback, useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { commands, type LocalLlmStatus } from "@/bindings";
import { useModelStore } from "@/stores/modelStore";
import { useSettings } from "@/hooks/useSettings";

/** 和后端 spext::local_llm::PROVIDER_ID 一致。 */
export const LOCAL_PROVIDER_ID = "spext_local";

export const isLocalProvider = (id: string | undefined | null) =>
  id === LOCAL_PROVIDER_ID;

/** 1234567890 → "1.2 GB"；MB 数 → 同样的写法。 */
export const formatBytes = (bytes: number) =>
  bytes >= 1024 ** 3
    ? `${(bytes / 1024 ** 3).toFixed(1)} GB`
    : `${Math.round(bytes / 1024 ** 2)} MB`;
export const formatMb = (mb: number) => formatBytes(mb * 1024 ** 2);

export const useLocalLlm = () => {
  const [status, setStatus] = useState<LocalLlmStatus | null>(null);
  const [starting, setStarting] = useState<Record<string, true>>({});
  const progress = useModelStore((s) => s.downloadProgress);
  const verifying = useModelStore((s) => s.verifyingModels);
  const { refreshSettings } = useSettings();

  const refresh = useCallback(async () => {
    try {
      setStatus(await commands.getLocalLlmStatus());
    } catch {
      // 后端没准备好时保持原样
    }
  }, []);

  useEffect(() => {
    void useModelStore.getState().initialize();
    void refresh();
    const events = [
      "model-download-complete",
      "model-download-failed",
      "model-download-cancelled",
    ];
    const unlisten = events.map((e) =>
      listen(e, () => {
        void refresh();
        void refreshSettings();
      }),
    );
    return () => {
      unlisten.forEach((p) => void p.then((f) => f()));
    };
  }, [refresh, refreshSettings]);

  const download = useCallback(
    (id: string) => {
      setStarting((s) => ({ ...s, [id]: true }));
      // 不等它：下载在后台进行，完成、失败由上面的事件刷新
      void commands.downloadLocalLlmModel(id).finally(() => {
        setStarting((s) => {
          const next = { ...s };
          delete next[id];
          return next;
        });
        void refresh();
        void refreshSettings();
      });
    },
    [refresh, refreshSettings],
  );

  const cancel = useCallback((id: string) => {
    void commands.cancelLocalLlmDownload(id);
  }, []);

  const remove = useCallback(
    async (id: string) => {
      await commands.deleteLocalLlmModel(id);
      await refresh();
    },
    [refresh],
  );

  const use = useCallback(
    async (id: string) => {
      await commands.useLocalLlmModel(id);
      await refreshSettings();
      await refresh();
    },
    [refresh, refreshSettings],
  );

  const downloading = (id: string) =>
    Boolean(starting[id]) || id in progress || Boolean(verifying[id]);

  return {
    status,
    refresh,
    download,
    cancel,
    remove,
    use,
    downloading,
    percent: (id: string) => Math.floor(progress[id]?.percentage ?? 0),
    verifying: (id: string) => Boolean(verifying[id]),
  };
};
