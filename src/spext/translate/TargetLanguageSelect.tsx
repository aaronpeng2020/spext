// 目标语言选择：常用语言 + 「其他语言…」自己填（模式编辑页、文字翻译设置用）。
import React, { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Dropdown } from "@/components/ui/Dropdown";
import { Input } from "@/components/ui/Input";
import {
  isBuiltinTarget,
  MAX_TARGET_CHARS,
  TARGET_LANGUAGES,
  targetLabel,
} from "./languages";

const NONE = "__none__";
const CUSTOM = "__custom__";

interface Props {
  value: string | null;
  onChange: (value: string | null) => void;
  /** 有「不翻译」这一项（模式编辑页）。 */
  allowNone?: boolean;
  disabled?: boolean;
}

export const TargetLanguageSelect: React.FC<Props> = ({
  value,
  onChange,
  allowNone = false,
  disabled = false,
}) => {
  const { t } = useTranslation();
  const custom = value !== null && !isBuiltinTarget(value);
  const [editing, setEditing] = useState(custom);
  const [draft, setDraft] = useState(custom ? (value ?? "") : "");
  useEffect(() => {
    const isCustom = value !== null && !isBuiltinTarget(value);
    setEditing(isCustom);
    setDraft(isCustom ? (value ?? "") : "");
  }, [value]);

  const options = [
    ...(allowNone ? [{ value: NONE, label: t("spext.translate.none") }] : []),
    ...TARGET_LANGUAGES.map((code) => ({
      value: code,
      label: targetLabel(t, code),
    })),
    { value: CUSTOM, label: t("spext.translate.custom") },
  ];
  const selected = editing ? CUSTOM : (value ?? (allowNone ? NONE : null));

  const commit = () => {
    const name = draft.trim();
    if (!name) {
      setEditing(custom);
      setDraft(custom ? (value ?? "") : "");
      return;
    }
    if (name !== value) onChange(name);
  };

  return (
    <div className="flex items-center gap-2">
      {editing && (
        <Input
          variant="compact"
          className="w-32"
          value={draft}
          maxLength={MAX_TARGET_CHARS}
          placeholder={t("spext.translate.customPlaceholder")}
          aria-label={t("spext.translate.custom")}
          disabled={disabled}
          autoFocus={!custom}
          onChange={(e) => setDraft(e.target.value)}
          onBlur={commit}
          onKeyDown={(e) => {
            if (e.key === "Enter") (e.target as HTMLInputElement).blur();
          }}
        />
      )}
      <Dropdown
        options={options}
        menuClassName="right-0 w-56"
        selectedValue={selected}
        disabled={disabled}
        onSelect={(v) => {
          if (v === CUSTOM) {
            setEditing(true);
            return;
          }
          setEditing(false);
          onChange(v === NONE ? null : v);
        }}
      />
    </div>
  );
};
