// 线上识别的前端状态（后端见 src-tauri/src/spext/asr.rs，设计见 docs/m1.md 工作包 6）。
import { create } from "zustand";
import { commands, type AsrProvider, type AsrSettings } from "@/bindings";

interface AsrStore {
  settings: AsrSettings | null;
  load: () => Promise<void>;
  /** 返回保存后的服务商，失败时返回错误代码或信息。 */
  saveProvider: (
    provider: AsrProvider,
    apiKey: string | null,
  ) => Promise<AsrProvider | string>;
  deleteProvider: (id: string) => Promise<string | null>;
  setDefaultRoute: (route: string) => Promise<string | null>;
  consent: () => Promise<string | null>;
}

export const useAsrStore = create<AsrStore>()((set, get) => ({
  settings: null,

  load: async () => {
    set({ settings: await commands.getAsrSettings() });
  },

  saveProvider: async (provider, apiKey) => {
    const result = await commands.saveAsrProvider(provider, apiKey);
    if (result.status === "error") return result.error;
    await get().load();
    return result.data;
  },

  deleteProvider: async (id) => {
    const result = await commands.deleteAsrProvider(id);
    await get().load();
    return result.status === "error" ? result.error : null;
  },

  setDefaultRoute: async (route) => {
    const result = await commands.setAsrDefaultRoute(route);
    await get().load();
    return result.status === "error" ? result.error : null;
  },

  consent: async () => {
    const result = await commands.setAsrConsent();
    await get().load();
    return result.status === "error" ? result.error : null;
  },
}));

export const LOCAL_ROUTE = "local";
export const ONLINE_PREFIX = "online:";
export const onlineRoute = (id: string) => `${ONLINE_PREFIX}${id}`;
export const providerIdOf = (route: string | null | undefined) =>
  route?.startsWith(ONLINE_PREFIX) ? route.slice(ONLINE_PREFIX.length) : null;

/** 新建自建识别翻译服务时的初始配置（识别时间大致和录音等长，超时给宽一些）。 */
export const GATEWAY_PRESET: Omit<AsrProvider, "id"> = {
  kind: "gateway",
  name: "",
  base_url: "http://127.0.0.1:8080",
  model: "",
  timeout_secs: 30,
};

/**
 * 启用了的自建识别翻译服务：默认识别方式选的是它，并且同意过上传。
 * 和后端 `AsrSettings::gateway` 的判断一致。
 */
export const activeGateway = (settings: AsrSettings): AsrProvider | null => {
  if (settings.consented_at == null) return null;
  const id = providerIdOf(settings.default_route);
  const provider = settings.providers?.find((p) => p.id === id);
  return provider?.kind === "gateway" ? provider : null;
};

/** 接口地址里的主机名（说明里显示录音会发到哪里）。 */
export const hostOf = (baseUrl: string) => {
  try {
    return new URL(baseUrl).host || baseUrl;
  } catch {
    return baseUrl;
  }
};
