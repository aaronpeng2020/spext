// 引导里「选识别模型」那一步的另一条路：填自建识别翻译服务的地址和密钥，不下载模型。
// 填好后先连一次，通了才启用（设成默认识别方式）。
import React, { useState } from "react";
import { useTranslation } from "react-i18next";
import { commands, type AsrProvider } from "@/bindings";
import { Button } from "@/components/ui/Button";
import { Input } from "@/components/ui/Input";
import {
  OnboardingShell,
  ScreenHeader,
  ScreenMain,
} from "@/components/onboarding/OnboardingShell";
import { GATEWAY_PRESET, onlineRoute, useAsrStore } from "./asrStore";
import { testErrorText } from "./errors";
import { useGateway } from "./useGateway";

interface Props {
  progress: { index: number; count: number };
  /** 预览引导时不保存。 */
  preview: boolean;
  onBack: () => void;
  onDone: () => void;
}

export const GatewayStep: React.FC<Props> = ({
  progress,
  preview,
  onBack,
  onDone,
}) => {
  const { t } = useTranslation();
  const current = useGateway();
  const { settings, saveProvider, consent, setDefaultRoute } = useAsrStore();
  const [url, setUrl] = useState(current?.base_url ?? "");
  const [key, setKey] = useState(
    (current && settings?.api_keys?.[current.id]) ?? "",
  );
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  /** 返回错误信息，成功时返回 null。 */
  const enable = async (): Promise<string | null> => {
    const provider: AsrProvider = current
      ? { ...current, base_url: url }
      : {
          ...GATEWAY_PRESET,
          id: "",
          name: t("spext.asr.gateway.name"),
          base_url: url,
        };
    const tested = await commands.testAsrProvider(provider, key);
    if (tested.status === "error") return tested.error;
    const saved = await saveProvider(provider, key);
    if (typeof saved === "string") return saved;
    return (await consent()) ?? (await setDefaultRoute(onlineRoute(saved.id)));
  };

  const submit = async () => {
    if (preview) return onDone();
    setBusy(true);
    setError(null);
    const problem = await enable();
    setBusy(false);
    if (problem) setError(testErrorText(t, problem));
    else onDone();
  };

  return (
    <OnboardingShell
      progress={progress}
      onBack={onBack}
      hint={error ?? ""}
      hintTone="warning"
      primary={
        <Button
          variant="primary"
          size="lg"
          disabled={busy || !url.trim()}
          onClick={() => void submit()}
        >
          {busy
            ? t("spext.asr.gateway.checking")
            : t("spext.asr.gateway.enable")}
        </Button>
      }
    >
      <ScreenMain
        header={
          <ScreenHeader
            title={t("spext.asr.gateway.title")}
            sub={t("spext.asr.gateway.subtitle")}
          />
        }
      >
        <form
          className="flex w-full max-w-[520px] flex-col gap-4 text-start"
          onSubmit={(e) => {
            e.preventDefault();
            if (!busy && url.trim()) void submit();
          }}
        >
          <label className="flex flex-col gap-1 text-small text-ink-2">
            {t("spext.asr.providers.baseUrl")}
            <Input
              autoFocus
              value={url}
              spellCheck={false}
              placeholder={t("spext.asr.gateway.urlPlaceholder")}
              onChange={(e) => setUrl(e.target.value)}
            />
          </label>
          <label className="flex flex-col gap-1 text-small text-ink-2">
            {t("spext.asr.providers.apiKey")}
            <Input
              type="password"
              value={key}
              onChange={(e) => setKey(e.target.value)}
            />
          </label>
          <p className="text-small text-ink-3">
            {t("spext.asr.gateway.privacy")}
          </p>
          {/* 回车提交 */}
          <button type="submit" className="hidden" />
        </form>
      </ScreenMain>
    </OnboardingShell>
  );
};

/** 「选识别模型」页底部的入口。 */
export const UseGatewayLink: React.FC<{ onClick: () => void }> = ({
  onClick,
}) => {
  const { t } = useTranslation();
  return (
    <button
      type="button"
      onClick={onClick}
      className="mt-[8px] flex-none cursor-pointer self-center text-small font-medium text-ink-2 underline underline-offset-2 hover:text-text"
    >
      {t("spext.asr.gateway.link")}
    </button>
  );
};
