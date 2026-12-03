// 引导里选完识别模型后的一步「下载校正模型」（可跳过）。下载在后台进行，不挡后面的步骤；
// 下载完成时如果 LLM 服务商还没配置好，后端会把「听写并校正」切到本机内置模型。
import React, { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/Button";
import {
  OnboardingShell,
  ScreenHeader,
  ScreenMain,
} from "@/components/onboarding/OnboardingShell";
import { formatBytes, formatMb, useLocalLlm } from "./useLocalLlm";
import { reasonText } from "./LocalLlmSettings";

interface Props {
  progress: { index: number; count: number };
  /** 预览引导时不下载。 */
  preview: boolean;
  onBack: () => void;
  onContinue: () => void;
}

export const CorrectionModelStep: React.FC<Props> = ({
  progress,
  preview,
  onBack,
  onContinue,
}) => {
  const { t } = useTranslation();
  const llm = useLocalLlm();
  const status = llm.status;
  const [pick, setPick] = useState<string | null>(null);

  useEffect(() => {
    if (status && pick === null) setPick(status.recommended ?? null);
  }, [status, pick]);

  const chosen = status?.models.find((m) => m.id === pick);
  const already = chosen?.downloaded || (chosen && llm.downloading(chosen.id));
  const canDownload = Boolean(status?.available && chosen && chosen.fits);

  const start = () => {
    if (chosen && !already && !preview) llm.download(chosen.id);
    onContinue();
  };

  return (
    <OnboardingShell
      progress={progress}
      onBack={onBack}
      hint={t("spext.localLlm.onboarding.hint")}
      primary={
        <div className="flex items-center gap-2">
          <Button variant="outline" size="lg" onClick={onContinue}>
            {t("spext.localLlm.onboarding.skip")}
          </Button>
          <Button
            variant="primary"
            size="lg"
            disabled={!canDownload && !already}
            onClick={start}
          >
            {already
              ? t("spext.localLlm.onboarding.continue")
              : t("spext.localLlm.onboarding.download")}
          </Button>
        </div>
      }
    >
      <ScreenMain
        header={
          <ScreenHeader
            title={t("spext.localLlm.onboarding.title")}
            sub={t("spext.localLlm.onboarding.sub")}
          />
        }
      >
        {status && (
          <div className="flex w-full max-w-[520px] flex-col gap-3 text-start">
            {!status.available ? (
              <div className="text-small text-ink-3">
                {t("spext.localLlm.unavailable")}
              </div>
            ) : (
              <>
                <div className="text-small text-ink-3">
                  {reasonText(status, t)}
                </div>
                <div role="radiogroup" className="flex flex-col gap-2">
                  {status.models.map((m) => (
                    <button
                      key={m.id}
                      type="button"
                      role="radio"
                      aria-checked={pick === m.id}
                      disabled={!m.fits}
                      onClick={() => setPick(m.id)}
                      className={`flex items-center justify-between rounded-lg border px-4 py-3 text-start ${
                        pick === m.id
                          ? "border-background-ui bg-wash"
                          : "border-line"
                      }`}
                    >
                      <span className="font-semibold">
                        {m.name}
                        {status.recommended === m.id && (
                          <span className="ms-2 text-small font-normal text-plum">
                            {t("spext.localLlm.recommended")}
                          </span>
                        )}
                      </span>
                      <span className="text-small text-ink-3">
                        {m.downloaded
                          ? t("spext.localLlm.onboarding.alreadyDownloaded")
                          : !m.fits
                            ? t("spext.localLlm.notFit")
                            : t("spext.localLlm.size", {
                                size: formatBytes(m.size_bytes),
                                memory: formatMb(m.memory_mb),
                              })}
                      </span>
                    </button>
                  ))}
                </div>
              </>
            )}
          </div>
        )}
      </ScreenMain>
    </OnboardingShell>
  );
};
