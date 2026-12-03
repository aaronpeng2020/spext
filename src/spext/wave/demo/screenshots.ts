// 给演示页各格截图（开发用）：先起开发服务器，再
//   bunx vite --port 1471 --strictPort &
//   bun src/spext/wave/demo/screenshots.ts http://localhost:1471 <输出目录> [格子 id,...]
// 每格在状态摆好后等 WAIT_MS 再截，录音类的格子这时正好在说话的中段。
import { chromium } from "@playwright/test";
import { mkdirSync } from "node:fs";
import { join } from "node:path";

const [base = "http://localhost:1471", out = "wave-shots", only] =
  process.argv.slice(2);
const WAIT_MS = Number(process.env.WAIT_MS ?? 1900);
mkdirSync(out, { recursive: true });

// 本机没装对应版本的浏览器时，用 CHROMIUM_PATH 指定一个已有的
const browser = await chromium.launch({
  executablePath: process.env.CHROMIUM_PATH || undefined,
});
const page = await browser.newPage({
  viewport: { width: Number(process.env.WIDTH ?? 1320), height: 2400 },
  deviceScaleFactor: 2,
});
page.on("console", (m) => {
  if (m.type() === "error") console.error("[page]", m.text());
});
page.on("pageerror", (e) => console.error("[pageerror]", e.message));
await page.goto(
  `${base}/src/spext/wave/demo/index.html${only ? `?only=${only}` : ""}`,
);
await page.waitForSelector("body[data-ready='1']", { timeout: 20000 });
await page.waitForTimeout(WAIT_MS);
await (await page.$("#grid"))?.screenshot({ path: join(out, "_grid.png") });
const cells = await page.$$(".cell");
for (const cell of cells) {
  const id = await cell.getAttribute("data-id");
  await (await cell.$(".desk"))?.screenshot({ path: join(out, `${id}.png`) });
}
console.log(`${cells.length} shots -> ${out}`);
await browser.close();
