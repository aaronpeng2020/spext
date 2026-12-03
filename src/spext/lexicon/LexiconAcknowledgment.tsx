// 「关于」页致谢里的 jieba 词典和 pinyin-data（个人词库用到的第三方数据，见 docs/m2.md「依赖和体积」）。
import React from "react";
import { useTranslation } from "react-i18next";
import { SettingContainer } from "@/components/ui/SettingContainer";

export const LexiconAcknowledgment: React.FC = () => {
  const { t } = useTranslation();
  return (
    <SettingContainer
      title={t("spext.lexicon.ack.title")}
      description={t("spext.lexicon.ack.description")}
      grouped={true}
      layout="stacked"
    >
      <div className="text-sm text-ink-3">{t("spext.lexicon.ack.details")}</div>
    </SettingContainer>
  );
};
