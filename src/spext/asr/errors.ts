// 保存和测试线上服务商时，后端返回的错误代码 → 界面文字。
import type { TFunction } from "i18next";

export const errorText = (t: TFunction, error: string) =>
  t(`spext.asr.errors.${error}`, {
    defaultValue: t("spext.asr.errors.save", { error }),
  });

/** 测试连接返回的错误以原因代码开头（`timeout: ...`）；配置没填对的直接是错误代码。 */
export const testErrorText = (t: TFunction, error: string) => {
  const invalid = t(`spext.asr.errors.${error}`, { defaultValue: "" });
  if (invalid) return invalid;
  const [code, ...rest] = error.split(": ");
  const reason = t(`spext.asr.reason.${code}`, { defaultValue: "" });
  if (!reason) return error;
  const detail = rest.join(": ");
  return detail ? `${reason}（${detail}）` : reason;
};
