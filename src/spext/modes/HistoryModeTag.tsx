// 历史记录每条旁边的模式名、识别方式和校正状态（记录时的值，后端见 src-tauri/src/spext/history.rs）。
import React, { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { commands, type AsrRecord, type CorrectionRecord } from "@/bindings";
import { HistoryAsrTag } from "@/spext/asr/HistoryAsrTag";
import { HistoryTranslationTag } from "@/spext/translate/HistoryTranslationTag";

interface Tags {
  mode: string | null;
  asr: AsrRecord | null;
  correction: CorrectionRecord | null;
}

const cache = new Map<string, Tags>();

const tagClass = "shrink min-w-0 truncate px-1.5 py-0.5 text-xs rounded border";

export const HistoryModeTag: React.FC<{ fileName: string }> = ({
  fileName,
}) => {
  const { t } = useTranslation();
  const [tags, setTags] = useState<Tags | null>(cache.get(fileName) ?? null);
  useEffect(() => {
    if (cache.has(fileName)) {
      setTags(cache.get(fileName) ?? null);
      return;
    }
    let alive = true;
    Promise.all([
      commands.getHistoryMode(fileName).catch(() => null),
      commands.getHistoryCorrection(fileName).catch(() => null),
      commands.getHistoryAsr(fileName).catch(() => null),
    ]).then(([mode, correction, asr]) => {
      const next = { mode: mode?.name ?? null, asr, correction };
      cache.set(fileName, next);
      if (alive) setTags(next);
    });
    return () => {
      alive = false;
    };
  }, [fileName]);
  if (!tags) return null;
  const c = tags.correction;
  const latency =
    c?.latency_ms != null
      ? t("spext.correction.history.latency", { ms: c.latency_ms })
      : "";
  let correctionTag: React.ReactNode = null;
  if (c) {
    const fellBack = c.status === "fallback";
    const label = fellBack
      ? t("spext.correction.history.fallback", {
          reason: t(`spext.correction.reason.${c.reason ?? "request_failed"}`, {
            defaultValue: c.reason ?? "",
          }),
        })
      : t(
          c.status === "unchanged"
            ? "spext.correction.history.unchanged"
            : "spext.correction.history.corrected",
        );
    correctionTag = (
      <span
        className={`${tagClass} ${
          fellBack
            ? "bg-amber-500/10 border-amber-500/40 text-amber-700 dark:text-amber-300"
            : "bg-wash border-line text-ink-3"
        }`}
        title={[t("spext.correction.history.tooltip"), latency]
          .filter(Boolean)
          .join(" · ")}
      >
        {label}
      </span>
    );
  }
  return (
    <>
      {tags.mode && (
        <span
          className={`${tagClass} bg-wash border-line text-ink-3`}
          title={t("spext.modes.historyTag")}
        >
          {tags.mode}
        </span>
      )}
      {tags.asr && <HistoryAsrTag record={tags.asr} />}
      <HistoryTranslationTag fileName={fileName} />
      {correctionTag}
    </>
  );
};
