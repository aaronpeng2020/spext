// 翻译的目标语言（和后端 crates/spext-core/src/translate/lang.rs 的 LANGUAGES 一致）。
// 模式和设置里存代码；用户自己填的语言名原样存。纯函数，spext.test.ts 里测。
import type { TFunction } from "i18next";

export const TARGET_LANGUAGES = [
  "en",
  "zh-Hans",
  "zh-Hant",
  "ja",
  "ko",
  "fr",
  "de",
  "es",
  "pt",
  "ru",
] as const;

export type TargetCode = (typeof TARGET_LANGUAGES)[number];

/** 目标语言名最多几个字（和后端 MAX_TARGET_CHARS 一致）。 */
export const MAX_TARGET_CHARS = 40;

export const isBuiltinTarget = (value: string): value is TargetCode =>
  (TARGET_LANGUAGES as readonly string[]).includes(value);

/** 存的值 → 界面上显示的语言名（内置语言按界面语言翻译，自己填的原样显示）。 */
export const targetLabel = (t: TFunction, value: string): string =>
  isBuiltinTarget(value) ? t(`spext.translate.lang.${value}`) : value;

/** 历史、悬浮窗里显示的「没成的原因」。 */
export const failureLabel = (t: TFunction, code: string | null): string =>
  t(`spext.translate.reason.${code ?? "request_failed"}`, {
    defaultValue: code ?? "",
  });
