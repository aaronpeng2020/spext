// 测悬浮窗各状态的 CPU（开发用）。步骤：
//   VITE_SPEXT_DEMO=1 bunx vite build --config src/spext/wave/demo/vite.perf.config.ts --outDir <目录>
//   bunx vite preview --config src/spext/wave/demo/vite.perf.config.ts --outDir <目录> --port 1472 --strictPort &
//   bun src/spext/wave/demo/perf.ts http://localhost:1472
// 每个场景单独开一个 266×50、2 倍像素的无头 Chromium 页面，状态摆好后先等 1.5 秒，再量 SECONDS 秒：
// - 渲染进程主线程：CDP Performance.getMetrics 的 TaskDuration 增量 ÷ 墙钟时间；
// - 整个浏览器（主进程 + GPU + 渲染进程）：ps 的累计 CPU 时间增量 ÷ 墙钟时间。
// 两个数字都是「占一个核的百分比」。
import { chromium } from "@playwright/test";
import { execFileSync } from "node:child_process";

const base = process.argv[2] ?? "http://localhost:1472";
const SECONDS = Number(process.env.SECONDS_PER_CASE ?? 10);
const MARK = `--spext-perf-${process.pid}`;

interface Case {
  name: string;
  query: string;
}
const cases: Case[] = [
  { name: "常驻、未显示（波纹）", query: "style=wave" },
  { name: "录音中·说话（波纹）", query: "style=wave" },
  { name: "录音中·安静（波纹）", query: "style=wave" },
  { name: "校正中（波纹）", query: "style=wave" },
  { name: "录音中·说话（波纹，减少动态效果）", query: "style=wave&reduced=1" },
  { name: "录音中·说话（Handy 精简，对照）", query: "style=minimal" },
  { name: "空页面（只有浏览器本身，基线）", query: "blank" },
];

const browser = await chromium.launch({
  executablePath: process.env.CHROMIUM_PATH || undefined,
  args: [MARK],
});

/** 浏览器进程树的累计 CPU 秒数。 */
const cpuSeconds = () => {
  const root = execFileSync("pgrep", ["-f", "--", MARK])
    .toString()
    .trim()
    .split("\n")[0];
  const pids = [root];
  for (let i = 0; i < pids.length; i++) {
    try {
      pids.push(
        ...execFileSync("pgrep", ["-P", pids[i]])
          .toString()
          .trim()
          .split("\n")
          .filter(Boolean),
      );
    } catch {
      // 没有子进程
    }
  }
  const out = execFileSync("ps", [
    "-o",
    "time=",
    "-p",
    pids.join(","),
  ]).toString();
  return out
    .trim()
    .split("\n")
    .map((s) => s.trim().split(":").map(Number))
    .reduce((sum, parts) => sum + parts.reduce((acc, v) => acc * 60 + v, 0), 0);
};

const rows: string[] = [];
for (const c of cases) {
  const page = await browser.newPage({
    viewport: { width: 266, height: 50 },
    deviceScaleFactor: 2,
  });
  const cdp = await page.context().newCDPSession(page);
  await cdp.send("Performance.enable");
  if (c.query === "blank") {
    await page.goto("about:blank");
  } else {
    await page.goto(
      `${base}/src/spext/wave/demo/frame.html?theme=dark&${c.query}`,
    );
    await page.waitForFunction(() => !!window.demo);
    await page.evaluate(async (name) => {
      const d = window.demo;
      if (name.startsWith("录音"))
        await d.record(name.includes("安静") ? "quiet" : "speech", true);
      else if (name.startsWith("校正")) await d.show("processing");
    }, c.name);
  }
  await page.waitForTimeout(1500);
  const metric = async () => {
    const { metrics } = await cdp.send("Performance.getMetrics");
    return metrics.find((m) => m.name === "TaskDuration")?.value ?? 0;
  };
  const t0 = await metric();
  const c0 = cpuSeconds();
  const w0 = performance.now();
  await page.waitForTimeout(SECONDS * 1000);
  const wall = (performance.now() - w0) / 1000;
  const t1 = await metric();
  const c1 = cpuSeconds();
  const main = ((t1 - t0) / wall) * 100;
  const total = ((c1 - c0) / wall) * 100;
  rows.push(`| ${c.name} | ${main.toFixed(1)}% | ${total.toFixed(1)}% |`);
  console.error(c.name, main.toFixed(2), total.toFixed(2));
  await page.close();
}
await browser.close();
console.log(
  "| 场景 | 渲染进程主线程 | 整个浏览器（含 GPU 进程） |\n|---|---|---|\n" +
    rows.join("\n"),
);
