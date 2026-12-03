// 「后处理」页服务商选「本机内置」时，代替 API 密钥和模型名两栏：按硬件的推荐、下载、选用、删除。
import React from "react";
import { useTranslation } from "react-i18next";
import type { DropdownOption } from "@/components/ui/Dropdown";
import { SettingContainer } from "@/components/ui/SettingContainer";
import { Alert } from "@/components/ui/Alert";
import Badge from "@/components/ui/Badge";
import { Button } from "@/components/ui/Button";
import type { LocalLlmStatus } from "@/bindings";
import {
  formatBytes,
  formatMb,
  isLocalProvider,
  useLocalLlm,
} from "./useLocalLlm";

/** 服务商下拉框里「本机内置」的名字跟随界面语言（设置里存的是英文）。 */
export const withLocalProviderLabel = (
  options: DropdownOption[],
  t: (key: string) => string,
): DropdownOption[] =>
  options.map((o) =>
    isLocalProvider(String(o.value))
      ? { ...o, label: t("spext.localLlm.providerLabel") }
      : o,
  );

/** 推荐理由（带内存数字）。 */
export const reasonText = (
  status: LocalLlmStatus,
  t: (key: string, vars?: Record<string, string>) => string,
) =>
  t(`spext.localLlm.reason.${status.reason}`, {
    total: formatMb(status.total_memory_mb),
    budget: formatMb(status.budget_mb),
    asr: formatMb(status.asr_memory_mb),
  });

export const LocalLlmSettings: React.FC = () => {
  const { t } = useTranslation();
  const llm = useLocalLlm();
  const status = llm.status;
  if (!status) return null;

  return (
    <SettingContainer
      title={t("spext.localLlm.title")}
      description={t("spext.localLlm.description")}
      descriptionMode="tooltip"
      layout="stacked"
      grouped={true}
    >
      <div className="flex flex-col gap-3">
        {!status.available && (
          <Alert variant="warning" contained>
            {t("spext.localLlm.unavailable")}
          </Alert>
        )}
        <div className="text-sm text-ink-3">{reasonText(status, t)}</div>
        {status.models.map((m) => {
          const inUse =
            status.active && status.selected === m.id && m.downloaded;
          const busy = llm.downloading(m.id);
          return (
            <div
              key={m.id}
              className="flex items-center justify-between gap-3 rounded-lg border border-line px-3 py-2"
            >
              <div className="min-w-0">
                <div className="flex items-center gap-2 text-sm font-semibold">
                  {m.name}
                  {status.recommended === m.id && (
                    <Badge variant="primary">
                      {t("spext.localLlm.recommended")}
                    </Badge>
                  )}
                  {inUse && (
                    <Badge variant="secondary">
                      {t("spext.localLlm.inUse")}
                    </Badge>
                  )}
                </div>
                <div className="text-xs text-ink-3">
                  {t("spext.localLlm.size", {
                    size: formatBytes(m.size_bytes),
                    memory: formatMb(m.memory_mb),
                  })}
                  {!m.fits && ` · ${t("spext.localLlm.notFit")}`}
                </div>
                <div className="text-xs text-ink-3">
                  {t("spext.localLlm.source", {
                    repo: m.repo,
                    license: m.license,
                  })}
                </div>
              </div>
              <div className="flex shrink-0 items-center gap-2">
                {busy ? (
                  <>
                    <span className="text-xs text-ink-3">
                      {llm.verifying(m.id)
                        ? t("spext.localLlm.verifying")
                        : t("spext.localLlm.downloading", {
                            percent: String(llm.percent(m.id)),
                          })}
                    </span>
                    <Button
                      variant="secondary"
                      size="sm"
                      onClick={() => llm.cancel(m.id)}
                    >
                      {t("spext.localLlm.cancel")}
                    </Button>
                  </>
                ) : m.downloaded ? (
                  <>
                    {!inUse && (
                      <Button
                        variant="secondary"
                        size="sm"
                        onClick={() => void llm.use(m.id)}
                      >
                        {t("spext.localLlm.use")}
                      </Button>
                    )}
                    <Button
                      variant="danger-ghost"
                      size="sm"
                      onClick={() => void llm.remove(m.id)}
                    >
                      {t("spext.localLlm.delete")}
                    </Button>
                  </>
                ) : (
                  <Button
                    variant="secondary"
                    size="sm"
                    disabled={!status.available}
                    onClick={() => llm.download(m.id)}
                  >
                    {t("spext.localLlm.download")}
                  </Button>
                )}
              </div>
            </div>
          );
        })}
      </div>
    </SettingContainer>
  );
};
