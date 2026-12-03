// 悬浮窗上的「线上」标识：这次录音会上传到线上服务识别（音频离开了本机）。
// 后端开始录音时发 spext-overlay-asr（服务商名，本地识别时为 null）。
import React, { useSyncExternalStore } from "react";
import { useTranslation } from "react-i18next";
import { listen } from "@tauri-apps/api/event";
import { CloudUpload } from "lucide-react";

// 悬浮窗隐藏时组件是卸载的，而后端在显示悬浮窗之前就发了事件，所以在模块载入时就订阅，
// 不跟着组件挂载。
let provider: string | null = null;
const subscribers = new Set<() => void>();
void listen<string | null>("spext-overlay-asr", (event) => {
  provider = event.payload;
  subscribers.forEach((notify) => notify());
}).catch(() => {});

const subscribe = (notify: () => void) => {
  subscribers.add(notify);
  return () => subscribers.delete(notify);
};

export const useOverlayAsr = (): string | null =>
  useSyncExternalStore(subscribe, () => provider);

/** 用线上识别时显示一朵带上传箭头的云；本地识别时什么都不画。 */
export const OnlineBadge: React.FC = () => {
  const { t } = useTranslation();
  const provider = useOverlayAsr();
  if (!provider) return null;
  const label = t("spext.asr.overlay.badge", { name: provider });
  return (
    <span
      className="spext-online"
      title={label}
      aria-label={label}
      role="img"
      style={{
        display: "inline-flex",
        flex: "none",
        color: "#3b82f6",
        marginRight: 6,
      }}
    >
      <CloudUpload width={14} height={14} strokeWidth={2.2} />
    </span>
  );
};
