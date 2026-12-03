// 模式的前端状态（后端见 src-tauri/src/spext/modes.rs）。
//
// 模式的快捷键存在 Handy 的 bindings 里，所以增删改之后要刷新 Handy 的设置（bindings、
// post_process_enabled 可能变了）。
import { create } from "zustand";
import { commands, type Mode } from "@/bindings";
import { useSettingsStore } from "@/stores/settingsStore";

interface ModesStore {
  modes: Mode[];
  loaded: boolean;
  /** 当前选中的 LLM 服务商是否配置好了（没配好时「听写并校正」会原样输出）。 */
  llmReady: boolean;
  load: () => Promise<void>;
  create: (name: string) => Promise<Mode | string>;
  /** 返回错误信息，成功时返回 null。 */
  update: (mode: Mode) => Promise<string | null>;
  remove: (id: string) => Promise<string | null>;
  move: (id: string, offset: -1 | 1) => Promise<string | null>;
}

const refreshHandySettings = () =>
  useSettingsStore.getState().refreshSettings();

export const useModesStore = create<ModesStore>()((set, get) => ({
  modes: [],
  loaded: false,
  llmReady: false,

  load: async () => {
    const [modes, llmReady] = await Promise.all([
      commands.getModes(),
      commands.getLlmReady().catch(() => false),
    ]);
    set({ modes, llmReady, loaded: true });
  },

  create: async (name) => {
    const result = await commands.createMode(name);
    if (result.status === "error") return result.error;
    set({ modes: [...get().modes, result.data] });
    await refreshHandySettings();
    return result.data;
  },

  update: async (mode) => {
    const previous = get().modes;
    set({ modes: previous.map((m) => (m.id === mode.id ? mode : m)) });
    const result = await commands.updateMode(mode);
    if (result.status === "error") {
      set({ modes: previous });
      return result.error;
    }
    set({
      modes: get().modes.map((m) => (m.id === mode.id ? result.data : m)),
    });
    await refreshHandySettings();
    return null;
  },

  remove: async (id) => {
    const result = await commands.deleteMode(id);
    if (result.status === "error") return result.error;
    set({ modes: get().modes.filter((m) => m.id !== id) });
    await refreshHandySettings();
    return null;
  },

  move: async (id, offset) => {
    const ids = get().modes.map((m) => m.id);
    const from = ids.indexOf(id);
    const to = from + offset;
    if (from < 0 || to < 0 || to >= ids.length) return null;
    [ids[from], ids[to]] = [ids[to], ids[from]];
    const result = await commands.reorderModes(ids);
    if (result.status === "error") return result.error;
    set({ modes: result.data });
    return null;
  },
}));
