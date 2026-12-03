// 历史面板的筛选（M2 工作包 2）：搜索、日期、模式、只看改过的。后端见 src-tauri/src/spext/entries.rs。
import type { HistoryEntry, HistoryFilter, SpextEntryExtra } from "@/bindings";

export type DateRange = "all" | "today" | "week" | "month";

export interface FilterState {
  query: string;
  range: DateRange;
  modeId: string;
  editedOnly: boolean;
}

export const EMPTY_FILTER: FilterState = {
  query: "",
  range: "all",
  modeId: "",
  editedOnly: false,
};

export const isFiltering = (f: FilterState) =>
  f.query.trim() !== "" || f.range !== "all" || f.modeId !== "" || f.editedOnly;

/** 本地时间的今天零点往前推（秒）。 */
const since = (range: DateRange, now: Date): number | null => {
  if (range === "all") return null;
  const start = new Date(now);
  start.setHours(0, 0, 0, 0);
  if (range === "week") start.setDate(start.getDate() - 6);
  if (range === "month") start.setDate(start.getDate() - 29);
  return Math.floor(start.getTime() / 1000);
};

export const toHistoryFilter = (
  f: FilterState,
  now: Date = new Date(),
): HistoryFilter => ({
  query: f.query.trim() || null,
  from: since(f.range, now),
  to: null,
  mode_id: f.modeId || null,
  edited_only: f.editedOnly,
});

/** 列表里显示的文本：改后 > 校正后 > 原文。 */
export const displayText = (
  entry: HistoryEntry,
  extra: SpextEntryExtra | undefined,
): string =>
  extra?.edited_text ?? (entry.post_processed_text || entry.transcription_text);
