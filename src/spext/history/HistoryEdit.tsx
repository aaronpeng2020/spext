// 历史面板里编辑一条、看三个版本、恢复（M2 工作包 2）。后端见 src-tauri/src/spext/entries.rs、learning.rs。
import React, { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import type { TFunction } from "i18next";
import {
  commands,
  type HistoryEntry,
  type Learned,
  type SpextEntryExtra,
} from "@/bindings";
import { notify } from "@/stores/noticeStore";
import { Button } from "@/components/ui/Button";
import { useHistoryTranslation } from "@/spext/translate/historyTranslation";

/** 保存后告诉用户学到了什么（一行）。 */
export const learnedText = (t: TFunction, l: Learned): string | null => {
  const pairs = (xs: [string, string][]) =>
    xs.map(([w, r]) => `${w} → ${r}`).join("、");
  if (l.learned.length > 0)
    return t("spext.history.learned", { pairs: pairs(l.learned) });
  if (l.rejected.length > 0)
    return t("spext.history.rejected", { pairs: pairs(l.rejected) });
  if (l.outcome === "rewrite") return t("spext.history.rewrite");
  return null;
};

export const HistoryEditor: React.FC<{
  entry: HistoryEntry;
  text: string;
  onDone: (edited: string | null, learned: Learned | null) => void;
}> = ({ entry, text, onDone }) => {
  const { t } = useTranslation();
  const [value, setValue] = useState(text);
  const [saving, setSaving] = useState(false);
  const ref = useRef<HTMLTextAreaElement>(null);

  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    el.focus();
    el.setSelectionRange(el.value.length, el.value.length);
  }, []);

  const save = async () => {
    if (value === text) {
      onDone(null, null);
      return;
    }
    setSaving(true);
    const r = await commands.saveHistoryEdit(entry.id, value);
    setSaving(false);
    if (r.status === "ok") {
      onDone(value, r.data);
    } else {
      notify({ title: t("spext.history.saveFailed") });
    }
  };

  return (
    <div className="w-full flex flex-col gap-2">
      <textarea
        ref={ref}
        value={value}
        rows={Math.min(8, Math.max(2, Math.ceil(value.length / 60)))}
        onChange={(e) => setValue(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Enter" && (e.metaKey || e.ctrlKey)) {
            e.preventDefault();
            void save();
          } else if (e.key === "Escape") {
            e.preventDefault();
            onDone(null, null);
          }
        }}
        aria-label={t("spext.history.edit")}
        className="w-full text-sm p-2 bg-background border border-line rounded-md focus:outline-none focus:border-logo-primary resize-y"
      />
      <div className="flex items-center gap-2">
        <Button
          size="sm"
          variant="primary"
          disabled={saving || !value.trim()}
          onClick={() => void save()}
        >
          {t("spext.history.save")}
        </Button>
        <Button
          size="sm"
          variant="secondary"
          onClick={() => onDone(null, null)}
        >
          {t("spext.history.cancel")}
        </Button>
        <span className="text-xs text-ink-3">
          {t("spext.history.editHint")}
        </span>
      </div>
    </div>
  );
};

/** 原文、校正后、改后三个版本；改过的可以恢复。 */
export const HistoryVersions: React.FC<{
  entry: HistoryEntry;
  extra: SpextEntryExtra | undefined;
  note: string | null;
  onRestored: () => void;
}> = ({ entry, extra, note, onRestored }) => {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const translation = useHistoryTranslation(entry.file_name);
  const raw = entry.transcription_text;
  const corrected =
    entry.post_processed_text && entry.post_processed_text !== raw
      ? entry.post_processed_text
      : null;
  const edited = extra?.edited_text ?? null;
  // 语音翻译（M4）：输出是译文，原文直接显示在下面，不用展开
  const translated = translation?.status === "translated" && !!corrected;
  if (!corrected && !edited && !note) return null;

  const restore = async () => {
    const r = await commands.clearHistoryEdit(entry.id);
    if (r.status === "ok") onRestored();
    else notify({ title: t("spext.history.saveFailed") });
  };

  const rows: [string, string][] = [
    [
      t(
        translated
          ? "spext.translate.history.source"
          : "spext.history.version.raw",
      ),
      raw,
    ],
  ];
  if (corrected)
    rows.push([
      t(
        translated
          ? "spext.translate.history.translation"
          : "spext.history.version.corrected",
      ),
      corrected,
    ]);
  if (edited) rows.push([t(`spext.history.version.${editKey(extra)}`), edited]);

  return (
    <div className="w-full text-xs text-ink-3">
      {translated && !open && (
        <div className="mb-1 flex gap-2">
          <span className="whitespace-nowrap">
            {t("spext.translate.history.source")}
          </span>
          <span className="text-ink-2 whitespace-pre-wrap break-words select-text">
            {raw}
          </span>
        </div>
      )}
      <div className="flex items-center gap-3">
        {edited && (
          <span className="px-1.5 py-0.5 rounded border border-line bg-wash">
            {t(`spext.history.edited.${editKey(extra)}`)}
          </span>
        )}
        {(corrected || edited) && (
          <button
            type="button"
            className="hover:text-logo-primary cursor-pointer"
            onClick={() => setOpen(!open)}
          >
            {t(open ? "spext.history.hideVersions" : "spext.history.versions")}
          </button>
        )}
        {edited && (
          <button
            type="button"
            className="hover:text-logo-primary cursor-pointer"
            onClick={() => void restore()}
            title={t("spext.history.restoreHint")}
          >
            {t("spext.history.restore")}
          </button>
        )}
        {note && <span className="text-ink-2">{note}</span>}
      </div>
      {open && (
        <dl className="mt-1 grid grid-cols-[auto_1fr] gap-x-3 gap-y-1">
          {rows.map(([label, text]) => (
            <React.Fragment key={label}>
              <dt className="whitespace-nowrap">{label}</dt>
              <dd className="text-ink-2 whitespace-pre-wrap break-words select-text">
                {text}
              </dd>
            </React.Fragment>
          ))}
        </dl>
      )}
    </div>
  );
};

const editKey = (extra: SpextEntryExtra | undefined) =>
  extra?.edit_source === "fix_last"
    ? "fixLast"
    : extra?.edit_source === "paste_original"
      ? "pasteOriginal"
      : "history";
