// 第一次选用线上识别时的说明：录音会上传到所配置的服务。确认后才生效（后端记下同意时间）。
import React, { useCallback, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import type { AsrProvider } from "@/bindings";
import { Button } from "@/components/ui/Button";
import { Dialog } from "@/components/ui/Dialog";
import { hostOf, useAsrStore } from "./asrStore";

/**
 * 返回 `ensureConsent(provider)`：已经同意过直接返回 true；否则弹出说明，用户点「启用」后返回 true。
 * 以及要渲染的对话框。
 */
export const useOnlineConsent = () => {
  const { t } = useTranslation();
  const consentedAt = useAsrStore((s) => s.settings?.consented_at ?? null);
  const consent = useAsrStore((s) => s.consent);
  const [pending, setPending] = useState<AsrProvider | null>(null);
  const resolver = useRef<((ok: boolean) => void) | null>(null);

  const ensureConsent = useCallback(
    (provider: AsrProvider) => {
      if (consentedAt != null) return Promise.resolve(true);
      setPending(provider);
      return new Promise<boolean>((resolve) => {
        resolver.current = resolve;
      });
    },
    [consentedAt],
  );

  const finish = async (ok: boolean) => {
    if (ok) ok = (await consent()) === null;
    setPending(null);
    resolver.current?.(ok);
    resolver.current = null;
  };

  const dialog = (
    <Dialog
      open={pending !== null}
      onOpenChange={(open) => {
        if (!open) void finish(false);
      }}
      title={t("spext.asr.consent.title")}
      closeLabel={t("spext.asr.consent.close")}
      footer={
        <div className="flex justify-end gap-2">
          <Button variant="secondary" onClick={() => void finish(false)}>
            {t("spext.asr.consent.cancel")}
          </Button>
          <Button variant="primary" onClick={() => void finish(true)}>
            {t("spext.asr.consent.confirm")}
          </Button>
        </div>
      }
    >
      {pending && (
        <div className="space-y-2 text-sm">
          <p>
            {t("spext.asr.consent.body", {
              name: pending.name,
              host: hostOf(pending.base_url),
            })}
          </p>
          {pending.kind === "gateway" && (
            <p>{t("spext.asr.gateway.consent")}</p>
          )}
          <p className="text-ink-3">{t("spext.asr.consent.overlay")}</p>
          <p className="text-ink-3">{t("spext.asr.consent.fallback")}</p>
        </div>
      )}
    </Dialog>
  );

  return { ensureConsent, dialog };
};
