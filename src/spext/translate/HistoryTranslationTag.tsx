// 历史记录每条旁边的翻译状态：「译成英文」、「已是目标语言」、「翻译失败：原因」（后端 spext::translate）。
import React from "react";
import { useTranslation } from "react-i18next";
import { useHistoryTranslation } from "./historyTranslation";
import { failureLabel, targetLabel } from "./languages";

const tagClass = "shrink min-w-0 truncate px-1.5 py-0.5 text-xs rounded border";

export const HistoryTranslationTag: React.FC<{ fileName: string }> = ({
  fileName,
}) => {
  const { t } = useTranslation();
  const r = useHistoryTranslation(fileName);
  if (!r) return null;
  const lang = targetLabel(t, r.target);
  const fellBack = r.status === "fallback";
  const label = fellBack
    ? t("spext.translate.history.fallback", {
        reason: failureLabel(t, r.reason),
      })
    : r.status === "same_language"
      ? t("spext.translate.history.sameLanguage", { lang })
      : t("spext.translate.history.translated", { lang });
  const latency =
    r.latency_ms != null
      ? t("spext.correction.history.latency", { ms: r.latency_ms })
      : "";
  return (
    <span
      className={`${tagClass} ${
        fellBack
          ? "bg-amber-500/10 border-amber-500/40 text-amber-700 dark:text-amber-300"
          : "bg-wash border-line text-ink-3"
      }`}
      title={[t("spext.translate.history.tooltip"), latency]
        .filter(Boolean)
        .join(" · ")}
    >
      {label}
    </span>
  );
};
