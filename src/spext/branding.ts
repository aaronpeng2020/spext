// SPEXT 自己的品牌常量和界面文字。
//
// 规矩：SPEXT 的逻辑写在 src/spext/ 下，上游 Handy 的文件只加调用点（见 docs/upstream.md）。
// 这样上游改翻译文件时，我们不会在 29 个语言文件里和它冲突。

import en from "./locales/en.json";
import zh from "./locales/zh.json";

export const APP_NAME = "SPEXT";
export const REPO_URL = "https://github.com/aaronpeng2020/spext";
export const RELEASES_URL = `${REPO_URL}/releases`;
export const HANDY_URL = "https://github.com/cjpais/Handy";

const SPEXT_STRINGS: Record<string, Record<string, unknown>> = { en, zh };

type Translation = Record<string, unknown>;

/** 把上游界面文字里的产品名 Handy 换成 SPEXT（递归处理嵌套的对象）。 */
const rebrandValue = (value: unknown): unknown => {
  if (typeof value === "string") return value.replace(/\bHandy\b/g, APP_NAME);
  if (Array.isArray(value)) return value.map(rebrandValue);
  if (value && typeof value === "object") {
    return Object.fromEntries(
      Object.entries(value).map(([k, v]) => [k, rebrandValue(v)]),
    );
  }
  return value;
};

/**
 * 给某个语言的上游翻译换产品名，再并入 SPEXT 自己的文字（放在 `spext.*` 下）。
 * 没有对应语言的 SPEXT 文字时由 i18next 回退到英文。
 */
export const brandTranslation = (
  langCode: string,
  translation: Translation,
): Translation => {
  const branded = rebrandValue(translation) as Translation;
  const own = SPEXT_STRINGS[langCode];
  return own ? { ...branded, spext: own } : branded;
};
