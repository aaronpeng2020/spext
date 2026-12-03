// 把后端「快捷键冲突」的错误翻成用户看得懂的话（错误格式见 spext::modes::find_conflict）。
import type { TFunction } from "i18next";

const CONFLICT_PREFIX = "spext-shortcut-conflict:";

/** 冲突时返回提示文字，其他错误返回 null（由调用方按原来的方式显示）。 */
export const spextShortcutError = (
  t: TFunction,
  error: unknown,
): string | null => {
  const text = String(error);
  const at = text.indexOf(CONFLICT_PREFIX);
  if (at < 0) return null;
  const rest = text.slice(at + CONFLICT_PREFIX.length);
  const [kind, ...nameParts] = rest.split(":");
  const raw = nameParts.join(":");
  const name =
    kind === "binding"
      ? t(`settings.general.shortcut.bindings.${raw}.name`, raw)
      : raw;
  return t("spext.modes.shortcut.conflict", { name });
};
