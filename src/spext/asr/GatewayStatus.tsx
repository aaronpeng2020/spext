// 底栏左边：启用自建识别翻译服务时显示它的名字，代替本地模型的选择框。
import React from "react";
import { useTranslation } from "react-i18next";
import { Cloud } from "lucide-react";

export const GatewayStatus: React.FC<{ name: string }> = ({ name }) => {
  const { t } = useTranslation();
  return (
    <span
      className="flex items-center gap-2"
      title={t("spext.asr.gateway.active", { name })}
    >
      <Cloud className="size-3" aria-hidden="true" />
      <span className="max-w-40 truncate">{name}</span>
    </span>
  );
};
