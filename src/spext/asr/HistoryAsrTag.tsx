// 历史记录每条的识别方式：本地、线上 · 服务商、线上失败已用本地、线上失败。
import React from "react";
import { useTranslation } from "react-i18next";
import type { AsrRecord } from "@/bindings";

const tagClass = "shrink min-w-0 truncate px-1.5 py-0.5 text-xs rounded border";
const neutral = "bg-wash border-line text-ink-3";
const online =
  "bg-blue-500/10 border-blue-500/40 text-blue-700 dark:text-blue-300";
const warn =
  "bg-amber-500/10 border-amber-500/40 text-amber-700 dark:text-amber-300";

export const HistoryAsrTag: React.FC<{ record: AsrRecord }> = ({ record }) => {
  const { t } = useTranslation();
  const reason = record.error
    ? t(`spext.asr.reason.${record.error}`, { defaultValue: record.error })
    : "";
  const name = record.provider ?? "";
  let label: string;
  let style: string;
  if (record.engine === "online" && !record.error) {
    label = t("spext.asr.history.online", { name });
    style = online;
  } else if (record.engine === "online") {
    label = t("spext.asr.history.failed", { reason });
    style = warn;
  } else if (record.error) {
    label = t("spext.asr.history.fellBack");
    style = warn;
  } else {
    label = t("spext.asr.history.local");
    style = neutral;
  }
  const title = [
    t("spext.asr.history.tooltip"),
    name,
    record.model ?? "",
    reason,
    record.latency_ms != null
      ? t("spext.asr.history.latency", { ms: record.latency_ms })
      : "",
  ]
    .filter(Boolean)
    .join(" · ");
  return (
    <span className={`${tagClass} ${style}`} title={title}>
      {label}
    </span>
  );
};
