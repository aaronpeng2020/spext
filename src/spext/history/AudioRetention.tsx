// 「高级」页历史分组里的「录音文件保留」（M2 工作包 2）：录音按期限清理，文字历史不删。
// 后端见 src-tauri/src/spext/retention.rs。
import React, { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { commands } from "@/bindings";
import { Dropdown } from "@/components/ui/Dropdown";
import { SettingContainer } from "@/components/ui/SettingContainer";

const CHOICES = [1, 7, 30, 0];

export const AudioRetentionSetting: React.FC<{ grouped?: boolean }> = ({
  grouped = true,
}) => {
  const { t } = useTranslation();
  const [days, setDays] = useState<number | null>(null);

  useEffect(() => {
    commands
      .getHistoryRetention()
      .then((r) => setDays(r.audio_days))
      .catch(() => {});
  }, []);

  return (
    <SettingContainer
      title={t("spext.history.audioRetention.title")}
      description={t("spext.history.audioRetention.description")}
      descriptionMode="tooltip"
      grouped={grouped}
    >
      <Dropdown
        options={CHOICES.map((d) => ({
          value: String(d),
          label:
            d === 0
              ? t("spext.history.audioRetention.forever")
              : t("spext.history.audioRetention.days", { count: d }),
        }))}
        selectedValue={days === null ? null : String(days)}
        onSelect={async (v) => {
          const r = await commands.setAudioRetentionDays(Number(v));
          if (r.status === "ok") setDays(r.data.audio_days);
        }}
      />
    </SettingContainer>
  );
};
