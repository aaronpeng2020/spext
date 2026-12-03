// 「模式」页底部的「文字翻译」：快捷键、两种语言、没有选中时翻译整个输入框。
// 后端见 src-tauri/src/spext/translate.rs（设置）、translate_text.rs（快捷键和流程）。
import React, { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { commands, type TranslateSettings as Settings } from "@/bindings";
import { notify } from "@/stores/noticeStore";
import { SettingContainer } from "@/components/ui/SettingContainer";
import { SettingsGroup } from "@/components/ui/SettingsGroup";
import { Switch } from "@/components/ui/Switch";
import { ModeShortcut } from "@/spext/modes/ModeShortcut";
import { TargetLanguageSelect } from "./TargetLanguageSelect";

/** 和后端 spext::translate_text::BINDING_ID 一致。 */
export const TRANSLATE_SELECTION_BINDING = "spext_translate_selection";

export const TranslateSettings: React.FC = () => {
  const { t } = useTranslation();
  const [settings, setSettings] = useState<Settings | null>(null);

  useEffect(() => {
    commands
      .getTranslateSettings()
      .then(setSettings)
      .catch(() => {});
  }, []);

  const save = async (changes: Partial<Settings>) => {
    if (!settings) return;
    const result = await commands.setTranslateSettings({
      ...settings,
      ...changes,
    });
    if (result.status === "ok") setSettings(result.data);
    else
      notify({
        title: t("spext.modes.errors.save", { error: String(result.error) }),
      });
  };

  return (
    <SettingsGroup title={t("spext.translate.text.title")}>
      <div className="px-4 pt-2 text-xs text-ink-3">
        {t("spext.translate.text.description")}
      </div>
      <SettingContainer
        title={t("spext.translate.text.shortcut")}
        description={t("spext.translate.text.shortcutDescription")}
        grouped
        layout="horizontal"
      >
        <ModeShortcut
          modeId={TRANSLATE_SELECTION_BINDING}
          modeName={t("spext.translate.text.title")}
        />
      </SettingContainer>
      {settings && (
        <>
          <SettingContainer
            title={t("spext.translate.text.foreign")}
            description={t("spext.translate.text.foreignDescription")}
            grouped
          >
            <TargetLanguageSelect
              value={settings.foreign ?? "en"}
              onChange={(v) => v && void save({ foreign: v })}
            />
          </SettingContainer>
          <SettingContainer
            title={t("spext.translate.text.native")}
            description={t("spext.translate.text.nativeDescription")}
            grouped
          >
            <TargetLanguageSelect
              value={settings.native ?? "zh-Hans"}
              onChange={(v) => v && void save({ native: v })}
            />
          </SettingContainer>
          <SettingContainer
            title={t("spext.translate.text.wholeField")}
            description={t("spext.translate.text.wholeFieldDescription")}
            grouped
          >
            <Switch
              checked={settings.whole_field_when_empty ?? false}
              onChange={(checked) =>
                void save({ whole_field_when_empty: checked })
              }
              ariaLabel={t("spext.translate.text.wholeField")}
            />
          </SettingContainer>
        </>
      )}
    </SettingsGroup>
  );
};
