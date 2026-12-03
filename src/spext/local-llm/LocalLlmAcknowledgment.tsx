// 「关于」页致谢里的 llama.cpp 和 Qwen3.5（本机内置校正模型）。
import React from "react";
import { useTranslation } from "react-i18next";
import { SettingContainer } from "@/components/ui/SettingContainer";

export const LocalLlmAcknowledgment: React.FC = () => {
  const { t } = useTranslation();
  return (
    <SettingContainer
      title={t("spext.localLlm.ack.title")}
      description={t("spext.localLlm.ack.description")}
      grouped={true}
      layout="stacked"
    >
      <div className="text-sm text-ink-3">
        {t("spext.localLlm.ack.details")}
      </div>
    </SettingContainer>
  );
};
