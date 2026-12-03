// 识别方式的下拉框：全局默认（本地 / 某个线上服务商），模式里多一项「跟随默认」。
import React, { useEffect } from "react";
import { useTranslation } from "react-i18next";
import { Dropdown } from "@/components/ui/Dropdown";
import { useSettings } from "@/hooks/useSettings";
import { useModelStore } from "@/stores/modelStore";
import {
  LOCAL_ROUTE,
  onlineRoute,
  providerIdOf,
  useAsrStore,
} from "./asrStore";
import { useOnlineConsent } from "./ConsentDialog";

const FOLLOW = "follow";

interface RouteSelectProps {
  /** 当前值；`null` = 跟随默认（只在 `allowFollow` 时有）。 */
  value: string | null;
  /** 选中后调用；返回错误信息或 null。 */
  onChange: (route: string | null) => Promise<string | null | void>;
  allowFollow?: boolean;
  disabled?: boolean;
}

export const useRouteLabel = () => {
  const { t } = useTranslation();
  const { getSetting } = useSettings();
  const models = useModelStore((s) => s.models);
  const providers = useAsrStore((s) => s.settings?.providers ?? []);
  const selectedModel = getSetting("selected_model") ?? "";
  const modelName =
    models.find((m) => m.id === selectedModel)?.name ?? selectedModel;
  return (route: string | null | undefined) => {
    const id = providerIdOf(route);
    const provider = id ? providers.find((p) => p.id === id) : undefined;
    if (provider) return t("spext.asr.route.online", { name: provider.name });
    return modelName
      ? t("spext.asr.route.local", { model: modelName })
      : t("spext.asr.route.localNoModel");
  };
};

export const RouteSelect: React.FC<RouteSelectProps> = ({
  value,
  onChange,
  allowFollow = false,
  disabled,
}) => {
  const { t } = useTranslation();
  const settings = useAsrStore((s) => s.settings);
  const load = useAsrStore((s) => s.load);
  const label = useRouteLabel();
  const { ensureConsent, dialog } = useOnlineConsent();

  useEffect(() => {
    if (!settings) void load();
  }, [settings, load]);

  const providers = settings?.providers ?? [];
  const defaultRoute = settings?.default_route ?? LOCAL_ROUTE;
  const options = [
    ...(allowFollow
      ? [
          {
            value: FOLLOW,
            label: t("spext.asr.route.follow", {
              current: label(defaultRoute),
            }),
          },
        ]
      : []),
    { value: LOCAL_ROUTE, label: label(LOCAL_ROUTE) },
    ...providers.map((p) => ({
      value: onlineRoute(p.id),
      label: label(onlineRoute(p.id)),
    })),
  ];
  // 引用的服务商被删掉了：模式按跟随默认显示，全局按本地显示（和后端的处理一致）
  const known = (route: string | null) =>
    route !== null && options.some((o) => o.value === route);
  const selected = known(value)
    ? (value as string)
    : allowFollow
      ? FOLLOW
      : LOCAL_ROUTE;

  const select = async (next: string) => {
    if (next === selected) return;
    const id = providerIdOf(next);
    const provider = id ? providers.find((p) => p.id === id) : undefined;
    if (provider && !(await ensureConsent(provider))) return;
    await onChange(next === FOLLOW ? null : next);
  };

  return (
    <>
      <Dropdown
        options={options}
        menuClassName="right-0 w-80 max-w-[calc(100vw-2rem)]"
        selectedValue={selected}
        onSelect={(v) => void select(v)}
        disabled={disabled}
      />
      {dialog}
    </>
  );
};
