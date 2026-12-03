// 历史记录每条旁边的模式名（记录时的名字，后端见 src-tauri/src/spext/history.rs）。
import React, { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { commands } from "@/bindings";

const cache = new Map<string, string | null>();

export const HistoryModeTag: React.FC<{ fileName: string }> = ({
  fileName,
}) => {
  const { t } = useTranslation();
  const [name, setName] = useState<string | null>(cache.get(fileName) ?? null);
  useEffect(() => {
    if (cache.has(fileName)) {
      setName(cache.get(fileName) ?? null);
      return;
    }
    let alive = true;
    commands
      .getHistoryMode(fileName)
      .then((mode) => {
        cache.set(fileName, mode?.name ?? null);
        if (alive) setName(mode?.name ?? null);
      })
      .catch(() => {});
    return () => {
      alive = false;
    };
  }, [fileName]);
  if (!name) return null;
  return (
    <span
      className="shrink min-w-0 truncate px-1.5 py-0.5 text-xs rounded bg-wash border border-line text-ink-3"
      title={t("spext.modes.historyTag")}
    >
      {name}
    </span>
  );
};
