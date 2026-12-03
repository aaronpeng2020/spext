// 开发用：在浏览器里跑真实的 RecordingOverlay，用模拟的 Tauri 事件驱动。
// 只在 vite 开发服务器里能打开（不在 vite.config.ts 的构建入口里，不进发布包）：
//   http://localhost:1420/src/spext/wave/demo/frame.html?theme=dark&style=wave
// 父页面（index.html）通过 iframe.contentWindow.demo 控制它。
import React from "react";
import ReactDOM from "react-dom/client";
import { mockIPC } from "@tauri-apps/api/mocks";
import { emit } from "@tauri-apps/api/event";
import RecordingOverlay from "@/overlay/RecordingOverlay";
import { applyTheme } from "@/lib/utils/theme";
import "@/i18n";
import traces from "./traces.json";

// 测性能时用 VITE_SPEXT_DEMO=1 单独做一次生产构建（见 perf.ts），平时只在开发服务器里能打开
if (!import.meta.env.DEV && !import.meta.env.VITE_SPEXT_DEMO) {
  throw new Error("demo is dev-only");
}

const q = new URLSearchParams(location.search);
const settings = {
  app_language: q.get("lang") ?? "zh",
  overlay_position: q.get("position") ?? "bottom",
  overlay_style: q.get("style") ?? "wave",
};

// 「减少动态效果」：Playwright 能按页面模拟，这里也允许用参数强制（给画廊里单独一格用）
if (q.get("reduced") === "1") {
  const real = window.matchMedia.bind(window);
  window.matchMedia = (query: string) => {
    const mql = real(query);
    if (query.includes("prefers-reduced-motion")) {
      Object.defineProperty(mql, "matches", { value: true });
    }
    return mql;
  };
}

// 截图时让「已输入」停住，不自己淡出
if (q.get("hold") === "1") {
  const style = document.createElement("style");
  style.textContent = ".spw-pill.phase-done { animation: none !important; }";
  document.head.append(style);
}

applyTheme((q.get("theme") as "light" | "dark" | null) ?? "light");

mockIPC(
  (cmd) => {
    if (cmd === "get_app_settings") return settings;
    return null;
  },
  { shouldMockEvents: true },
);

type Trace = { durationMs: number; frames: [number, number[]][] };
const TRACES = traces as unknown as Record<string, Trace>;

let playTimer: ReturnType<typeof setTimeout> | undefined;
const stopPlay = () => clearTimeout(playTimer);

/** 按录下的节奏发 mic-level；loop 时循环播放。 */
const play = (name: string, loop = true, fromMs = 0) => {
  stopPlay();
  const trace = TRACES[name];
  if (!trace) throw new Error(`no trace ${name}`);
  let i = trace.frames.findIndex(([t]) => t >= fromMs);
  if (i < 0) i = 0;
  const start = performance.now() - fromMs;
  let base = 0;
  const tick = () => {
    const now = performance.now() - start;
    while (i < trace.frames.length && trace.frames[i][0] + base <= now) {
      void emit("mic-level", trace.frames[i][1]);
      i++;
    }
    if (i >= trace.frames.length) {
      if (!loop) return;
      i = 0;
      base += trace.durationMs;
    }
    playTimer = setTimeout(tick, 8);
  };
  tick();
};

const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));

const demo = {
  traces: Object.keys(TRACES),
  setMode: (name: string | null) => emit("spext-overlay-mode", name),
  show: (state: string) => emit("show-overlay", state),
  ready: () => emit("recording-ready"),
  play,
  stopPlay,
  done: () => emit("spext-overlay-done"),
  notice: (code: string, level = "warning") =>
    emit("overlay-notice", {
      code,
      level,
      source: "dictation",
      detail: null,
    }).then(() => emit("show-overlay", "notice")),
  hide: () => {
    stopPlay();
    return emit("hide-overlay");
  },
  /** 开始录音（准备中 → 录音中）并播放一段音量。 */
  record: async (trace = "speech", loop = true, fromMs = 0) => {
    await demo.setMode("听写并校正");
    await demo.show("recording");
    await wait(250);
    await demo.ready();
    play(trace, loop, fromMs);
  },
  /** 一次完整的「听写并校正」：说话 → 识别 → 校正 → 已输入 / 退回。 */
  flow: async (trace = "speech", outcome: "done" | "fallback" = "done") => {
    await demo.record(trace, false);
    await wait(TRACES[trace].durationMs);
    stopPlay();
    await demo.show("transcribing");
    await wait(700);
    await demo.show("processing");
    await wait(1100);
    if (outcome === "done") {
      await demo.done();
      await wait(720);
      await demo.hide();
    } else {
      await demo.notice("PostProcessFailed");
      await wait(4000);
      await demo.hide();
    }
  },
};

declare global {
  interface Window {
    demo: typeof demo;
  }
}
window.demo = demo;

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <RecordingOverlay />
  </React.StrictMode>,
);
