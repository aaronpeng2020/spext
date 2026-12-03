// 悬浮窗上显示当前模式：后端开始录音时发 spext-overlay-mode（模式名，不属于模式时为 null）。
import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import "./overlayMode.css";

export const useOverlayMode = (): string | null => {
  const [name, setName] = useState<string | null>(null);
  useEffect(() => {
    const pending = listen<string | null>("spext-overlay-mode", (event) =>
      setName(event.payload),
    );
    return () => {
      void pending.then((unlisten) => unlisten());
    };
  }, []);
  return name;
};
