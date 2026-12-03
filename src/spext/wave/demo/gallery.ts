// 演示页的画廊：每格一个 iframe（frame.html），各自摆到一个状态上。
// Playwright 截图脚本（screenshots.ts）按 data-id 截各格。
if (!import.meta.env.DEV) throw new Error("demo is dev-only");

type Demo = Window["demo"];
type Bg = "white" | "black" | "wall" | "doc";

interface Cell {
  id: string;
  title: string;
  theme: "light" | "dark";
  bg: Bg;
  style?: "wave" | "minimal";
  position?: "top" | "bottom";
  reduced?: boolean;
  lang?: string;
  /** 「已输入」不淡出（截图用）。 */
  hold?: boolean;
  setup: (d: Demo) => Promise<unknown>;
}

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

// 突然大声的那一段在 2.75 秒处，从 2.3 秒开始放，截图时正好在大声的地方
const recording = (trace: string) => (d: Demo) =>
  d.record(trace, true, trace === "loud" ? 2300 : 0);
const working = (state: "transcribing" | "processing") => async (d: Demo) => {
  await d.setMode("听写并校正");
  await d.show(state);
};
const done = async (d: Demo) => {
  await d.setMode("听写并校正");
  await d.show("processing");
  await sleep(300);
  await d.done();
};
const fallback = async (d: Demo) => {
  await d.setMode("听写并校正");
  await d.show("processing");
  await sleep(200);
  await d.notice("PostProcessFailed", "warning");
};
const notice = async (d: Demo) => {
  await d.show("transcribing");
  await sleep(200);
  await d.notice("TranscriptionFailed", "error");
};
const arming = async (d: Demo) => {
  await d.setMode("听写并校正");
  await d.show("recording");
};

const CELLS: Cell[] = [];
for (const theme of ["light", "dark"] as const) {
  const t = theme === "light" ? "浅色" : "深色";
  CELLS.push(
    {
      id: `${theme}-arming`,
      title: `${t} · 准备中（麦克风还没来声音）`,
      theme,
      bg: "white",
      setup: arming,
    },
    {
      id: `${theme}-quiet`,
      title: `${t} · 录音中：安静`,
      theme,
      bg: "white",
      setup: recording("quiet"),
    },
    {
      id: `${theme}-speech`,
      title: `${t} · 录音中：正常说话`,
      theme,
      bg: "white",
      setup: recording("speech"),
    },
    {
      id: `${theme}-loud`,
      title: `${t} · 录音中：突然大声`,
      theme,
      bg: "white",
      setup: recording("loud"),
    },
    {
      id: `${theme}-choppy`,
      title: `${t} · 录音中：断续说话`,
      theme,
      bg: "white",
      setup: recording("choppy"),
    },
    {
      id: `${theme}-transcribing`,
      title: `${t} · 识别中`,
      theme,
      bg: "white",
      setup: working("transcribing"),
    },
    {
      id: `${theme}-correcting`,
      title: `${t} · 校正中（LLM）`,
      theme,
      bg: "white",
      setup: working("processing"),
    },
    {
      id: `${theme}-done`,
      title: `${t} · 已输入`,
      theme,
      bg: "white",
      hold: true,
      setup: done,
    },
    {
      id: `${theme}-fallback`,
      title: `${t} · 退回原文`,
      theme,
      bg: "white",
      setup: fallback,
    },
    {
      id: `${theme}-notice`,
      title: `${t} · 其他提示（识别失败）`,
      theme,
      bg: "white",
      setup: notice,
    },
  );
}
// 不同桌面背景（主题 × 背景）
for (const theme of ["light", "dark"] as const) {
  for (const bg of ["white", "black", "wall", "doc"] as const) {
    CELLS.push({
      id: `bg-${theme}-${bg}`,
      title: `${theme === "light" ? "浅色" : "深色"}主题 · ${{ white: "白色桌面", black: "黑色桌面", wall: "彩色壁纸", doc: "文档" }[bg]}`,
      theme,
      bg,
      setup: recording("speech"),
    });
  }
}
CELLS.push(
  {
    id: "top-light",
    title: "位置：顶部（浅色）",
    theme: "light",
    bg: "wall",
    position: "top",
    setup: recording("speech"),
  },
  {
    id: "top-dark-correcting",
    title: "位置：顶部 · 校正中（深色）",
    theme: "dark",
    bg: "black",
    position: "top",
    setup: working("processing"),
  },
  {
    id: "reduced-speech",
    title: "减少动态效果 · 录音中",
    theme: "light",
    bg: "white",
    reduced: true,
    setup: recording("speech"),
  },
  {
    id: "reduced-correcting",
    title: "减少动态效果 · 校正中",
    theme: "dark",
    bg: "black",
    reduced: true,
    setup: working("processing"),
  },
  {
    id: "en-speech",
    title: "英文界面 · 录音中",
    theme: "light",
    bg: "white",
    lang: "en",
    setup: recording("speech"),
  },
  {
    id: "en-fallback",
    title: "英文界面 · 退回原文",
    theme: "dark",
    bg: "black",
    lang: "en",
    setup: fallback,
  },
  {
    id: "handy-minimal",
    title: "对照：Handy 原来的「精简」",
    theme: "light",
    bg: "white",
    style: "minimal",
    setup: recording("speech"),
  },
  {
    id: "handy-minimal-dark",
    title: "对照：Handy「精简」（深色）",
    theme: "dark",
    bg: "black",
    style: "minimal",
    setup: recording("speech"),
  },
);

const grid = document.getElementById("grid") as HTMLElement;
const frames = new Map<string, HTMLIFrameElement>();

const frameDemo = async (iframe: HTMLIFrameElement): Promise<Demo> => {
  for (let i = 0; i < 200; i++) {
    const d = (iframe.contentWindow as (Window & { demo?: Demo }) | null)?.demo;
    if (d) return d;
    await sleep(25);
  }
  throw new Error("frame did not load");
};

const only = new URLSearchParams(location.search).get("only");
for (const cell of CELLS) {
  if (only && !only.split(",").includes(cell.id)) continue;
  const el = document.createElement("div");
  el.className = "cell";
  el.dataset.id = cell.id;
  const h = document.createElement("h2");
  h.textContent = cell.title;
  const desk = document.createElement("div");
  desk.className = `desk bg-${cell.bg} ${cell.position ?? "bottom"}`;
  const iframe = document.createElement("iframe");
  const params = new URLSearchParams({
    theme: cell.theme,
    style: cell.style ?? "wave",
    position: cell.position ?? "bottom",
    lang: cell.lang ?? "zh",
    reduced: cell.reduced ? "1" : "0",
    hold: cell.hold ? "1" : "0",
  });
  iframe.src = `./frame.html?${params}`;
  desk.append(iframe);
  el.append(h, desk);
  grid.append(el);
  frames.set(cell.id, iframe);
}

const setupAll = async () => {
  await Promise.all(
    CELLS.filter((c) => frames.has(c.id)).map(async (c) => {
      const d = await frameDemo(frames.get(c.id) as HTMLIFrameElement);
      await d.hide();
      await sleep(350);
      await c.setup(d);
    }),
  );
  document.body.dataset.ready = "1";
};

const runFlow = async (outcome: "done" | "fallback") => {
  for (const [id, f] of frames) {
    if (id.startsWith("handy")) continue;
    const d = await frameDemo(f);
    void d
      .hide()
      .then(() => sleep(350))
      .then(() => d.flow("speech", outcome));
  }
};

document
  .getElementById("replay")
  ?.addEventListener("click", () => void setupAll());
document
  .getElementById("flow")
  ?.addEventListener("click", () => void runFlow("done"));
document
  .getElementById("flow-fallback")
  ?.addEventListener("click", () => void runFlow("fallback"));

void setupAll();
