// 一个模式的快捷键：点一下录新的组合键（沿用 Handy 的录制流程 useShortcutCapture，
// 保存走 Handy 的 change_binding，冲突检测在后端）。
import React, { useRef } from "react";
import { useTranslation } from "react-i18next";
import { formatKeyCombination } from "@/lib/utils/keyboard";
import { ResetButton } from "@/components/ui/ResetButton";
import { useSettings } from "@/hooks/useSettings";
import { useOsType } from "@/hooks/useOsType";
import { useShortcutCapture } from "@/hooks/useShortcutCapture";
import { usePressAway } from "@/hooks/usePressAway";

interface ModeShortcutProps {
  modeId: string;
  modeName: string;
}

export const ModeShortcut: React.FC<ModeShortcutProps> = ({
  modeId,
  modeName,
}) => {
  const { t } = useTranslation();
  const { getSetting, resetBinding, isUpdating, refreshSettings } =
    useSettings();
  const osType = useOsType();
  // 失败时（例如冲突）录到的组合键不会保存，刷新一次让显示回到已保存的值。
  const { capturing, partial, start, cancel } = useShortcutCapture(
    modeId,
    osType,
    { onDone: () => void refreshSettings() },
  );
  const ref = useRef<HTMLDivElement | null>(null);
  usePressAway(capturing, ref, cancel);

  const binding = (getSetting("bindings") ?? {})[modeId];
  const current = binding?.current_binding?.trim() ?? "";
  const canReset =
    !!binding?.default_binding && binding.default_binding !== current;

  return (
    <div className="flex items-center gap-1">
      {capturing ? (
        <div
          ref={ref}
          className="px-2 py-1 text-sm font-semibold border border-logo-primary bg-logo-primary/20 rounded-md"
        >
          {partial
            ? formatKeyCombination(partial, osType)
            : t("settings.general.shortcut.pressKeys")}
        </div>
      ) : (
        <button
          type="button"
          className={`px-2 py-1 text-sm rounded-md border cursor-pointer hover:bg-logo-primary/10 hover:border-logo-primary ${
            current
              ? "font-semibold bg-wash border-line-strong"
              : "text-ink-3 border-dashed border-line-strong"
          }`}
          onClick={() => void start()}
          aria-label={t("spext.modes.shortcut.change", { name: modeName })}
        >
          {current
            ? formatKeyCombination(current, osType)
            : t("spext.modes.shortcut.none")}
        </button>
      )}
      {canReset && (
        <ResetButton
          ariaLabel={t("common.resetSetting", { setting: modeName })}
          onClick={() => resetBinding(modeId)}
          disabled={isUpdating(`binding_${modeId}`)}
        />
      )}
    </div>
  );
};
