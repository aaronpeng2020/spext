// 历史面板顶上的搜索和筛选（M2 工作包 2）。
import React, { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Search, X } from "lucide-react";
import { Dropdown } from "@/components/ui/Dropdown";
import { useModesStore } from "@/spext/modes/modesStore";
import {
  EMPTY_FILTER,
  isFiltering,
  type DateRange,
  type FilterState,
} from "./historyFilter";

const RANGES: DateRange[] = ["all", "today", "week", "month"];

export const HistoryToolbar: React.FC<{
  filter: FilterState;
  onChange: (f: FilterState) => void;
  total: number | null;
}> = ({ filter, onChange, total }) => {
  const { t } = useTranslation();
  const modes = useModesStore((s) => s.modes);
  const loaded = useModesStore((s) => s.loaded);
  const load = useModesStore((s) => s.load);
  const [query, setQuery] = useState(filter.query);

  useEffect(() => {
    if (!loaded) void load();
  }, [loaded, load]);

  // 打字停下 250 毫秒再查
  useEffect(() => {
    if (query === filter.query) return;
    const timer = setTimeout(() => onChange({ ...filter, query }), 250);
    return () => clearTimeout(timer);
  }, [query, filter, onChange]);

  useEffect(() => {
    if (filter.query === "") setQuery("");
  }, [filter.query]);

  return (
    <div className="px-4 flex flex-wrap items-center gap-2">
      <div className="relative flex-1 min-w-48">
        <Search className="absolute start-2 top-1/2 -translate-y-1/2 w-3.5 h-3.5 text-ink-3" />
        <input
          type="search"
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          placeholder={t("spext.history.search")}
          aria-label={t("spext.history.search")}
          className="w-full ps-7 pe-2 py-1 text-sm bg-background border border-line rounded-md focus:outline-none focus:border-logo-primary"
        />
      </div>
      <Dropdown
        options={RANGES.map((r) => ({
          value: r,
          label: t(`spext.history.range.${r}`),
        }))}
        selectedValue={filter.range}
        onSelect={(v) => onChange({ ...filter, range: v as DateRange })}
      />
      <Dropdown
        options={[
          { value: "", label: t("spext.history.allModes") },
          ...modes.map((m) => ({ value: m.id, label: m.name })),
        ]}
        selectedValue={filter.modeId}
        onSelect={(v) => onChange({ ...filter, modeId: v })}
      />
      <label className="flex items-center gap-1 text-sm text-ink-2">
        <input
          type="checkbox"
          checked={filter.editedOnly}
          onChange={(e) =>
            onChange({ ...filter, editedOnly: e.target.checked })
          }
        />
        {t("spext.history.editedOnly")}
      </label>
      {isFiltering(filter) && (
        <span className="flex items-center gap-1 text-xs text-ink-3">
          {total !== null && t("spext.history.matches", { count: total })}
          <button
            type="button"
            className="p-0.5 hover:text-logo-primary cursor-pointer"
            title={t("spext.history.clearFilter")}
            aria-label={t("spext.history.clearFilter")}
            onClick={() => onChange(EMPTY_FILTER)}
          >
            <X className="w-3.5 h-3.5" />
          </button>
        </span>
      )}
    </div>
  );
};
