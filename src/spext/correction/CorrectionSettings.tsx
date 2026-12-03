// 「后处理」页的「校正保护」：LLM 的时间预算、「粘贴原文」快捷键（后端见 src-tauri/src/spext/correction.rs、undo.rs）。
import React, { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { commands } from "@/bindings";
import { SettingsGroup } from "@/components/ui/SettingsGroup";
import { SettingContainer } from "@/components/ui/SettingContainer";
import { Input } from "@/components/ui/Input";
import { ModeShortcut } from "@/spext/modes/ModeShortcut";

/** 和后端 spext::undo::BINDING_ID 一致。 */
export const PASTE_ORIGINAL_BINDING = "spext_paste_original";

const MIN_SECONDS = 0.5;
const MAX_SECONDS = 30;

export const CorrectionSettings: React.FC = () => {
  const { t } = useTranslation();
  const [seconds, setSeconds] = useState<string>("");

  useEffect(() => {
    commands
      .getCorrectionSettings()
      .then((s) => setSeconds(String(s.timeout_ms / 1000)))
      .catch(() => {});
  }, []);

  const save = async () => {
    const value = Number(seconds);
    if (!Number.isFinite(value)) return;
    const clamped = Math.min(MAX_SECONDS, Math.max(MIN_SECONDS, value));
    const result = await commands.setCorrectionSettings({
      timeout_ms: Math.round(clamped * 1000),
    });
    if (result.status === "ok") {
      setSeconds(String(result.data.timeout_ms / 1000));
    }
  };

  return (
    <SettingsGroup title={t("spext.correction.title")}>
      <SettingContainer
        title={t("spext.correction.timeout.title")}
        description={t("spext.correction.timeout.description")}
        grouped
        layout="horizontal"
      >
        <div className="flex items-center gap-2">
          <Input
            type="number"
            variant="compact"
            className="w-20"
            min={MIN_SECONDS}
            max={MAX_SECONDS}
            step={0.1}
            value={seconds}
            aria-label={t("spext.correction.timeout.title")}
            onChange={(e) => setSeconds(e.target.value)}
            onBlur={() => void save()}
            onKeyDown={(e) => {
              if (e.key === "Enter") void save();
            }}
          />
          <span className="text-sm text-ink-3">
            {t("spext.correction.timeout.unit")}
          </span>
        </div>
      </SettingContainer>
      <SettingContainer
        title={t("spext.correction.undo.title")}
        description={t("spext.correction.undo.description")}
        grouped
        layout="horizontal"
      >
        <ModeShortcut
          modeId={PASTE_ORIGINAL_BINDING}
          modeName={t("spext.correction.undo.title")}
        />
      </SettingContainer>
    </SettingsGroup>
  );
};
