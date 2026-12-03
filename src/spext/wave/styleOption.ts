// 设置里「悬浮窗」下拉框加上「波纹」（放在「无」后面、Handy 原来的样式前面）。
import type { TFunction } from "i18next";

export interface StyleOption {
  value: string;
  label: string;
}

export const withWaveOption = (
  options: StyleOption[],
  t: TFunction,
): StyleOption[] => {
  if (options.some((o) => o.value === "wave")) return options;
  const wave = { value: "wave", label: t("spext.wave.styleOption") };
  const at = options.findIndex((o) => o.value === "none") + 1;
  return [...options.slice(0, at), wave, ...options.slice(at)];
};
