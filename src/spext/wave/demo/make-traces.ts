// 生成演示页用的模拟音量数据（只在开发时手动跑一次，结果 traces.json 入库）：
//   bun src/spext/wave/demo/make-traces.ts
// 用 macOS 的 say 合成中文语音，按真实麦克风的电平缩放、叠上室内底噪，再用和后端
// `audio_toolkit/audio/visualizer.rs` 同样的算法（512 点 FFT、400–4000 Hz 16 个频段、
// 同样的 dB 范围和曲线）算出 mic-level 事件。事件节奏也照后端：VAD 每次送 480 个采样，
// 攒够 512 个出一帧（约 60 ms 一帧），再经过 33 ms 的节流。
import { execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const SR = 16000;
const WINDOW = 512;
const BUCKETS = 16;
const DB_MIN = -68;
const DB_MAX = -30;
const GAIN = 1.3;
const CURVE = 0.7;
const CHUNK = 480;

const tmp = mkdtempSync(join(tmpdir(), "spext-wave-"));

const speak = (text: string): Float32Array => {
  const aiff = join(tmp, "s.aiff");
  const wav = join(tmp, "s.wav");
  execFileSync("say", ["-v", "Tingting", "-o", aiff, text]);
  execFileSync("afconvert", [
    "-f",
    "WAVE",
    "-d",
    "LEI16@16000",
    "-c",
    "1",
    aiff,
    wav,
  ]);
  const buf = readFileSync(wav);
  // 找 data 块
  let off = 12;
  while (off < buf.length) {
    const id = buf.toString("ascii", off, off + 4);
    const size = buf.readUInt32LE(off + 4);
    if (id === "data") {
      const n = size / 2;
      const out = new Float32Array(n);
      for (let i = 0; i < n; i++)
        out[i] = buf.readInt16LE(off + 8 + i * 2) / 32768;
      return out;
    }
    off += 8 + size;
  }
  throw new Error("no data chunk");
};

const rms = (x: Float32Array) =>
  Math.sqrt(x.reduce((s, v) => s + v * v, 0) / x.length);
const db = (x: number) => 20 * Math.log10(x);

// 确定性的伪随机数，保证每次生成一样
let seed = 7;
const rand = () => {
  seed = (seed * 1664525 + 1013904223) >>> 0;
  return seed / 4294967296;
};

/** 室内底噪（粗略的粉噪），RMS 为 dBFS。 */
const roomNoise = (seconds: number, dbfs: number) => {
  const n = Math.round(seconds * SR);
  const out = new Float32Array(n);
  let b0 = 0,
    b1 = 0,
    b2 = 0;
  for (let i = 0; i < n; i++) {
    const w = rand() * 2 - 1;
    b0 = 0.99765 * b0 + w * 0.099046;
    b1 = 0.963 * b1 + w * 0.2965164;
    b2 = 0.57 * b2 + w * 1.0526913;
    out[i] = b0 + b1 + b2 + w * 0.1848;
  }
  const g = 10 ** (dbfs / 20) / rms(out);
  return out.map((v) => v * g);
};

/** 把语音缩放到「说话时」的 RMS（只算有声部分）。 */
const atLevel = (x: Float32Array, dbfs: number) => {
  const voiced = x.filter((v) => Math.abs(v) > 0.01);
  const g = 10 ** (dbfs / 20) / rms(Float32Array.from(voiced));
  return x.map((v) => Math.max(-1, Math.min(1, v * g)));
};

const silence = (s: number) => new Float32Array(Math.round(s * SR));
const concat = (...parts: Float32Array[]) => {
  const out = new Float32Array(parts.reduce((s, p) => s + p.length, 0));
  let o = 0;
  for (const p of parts) {
    out.set(p, o);
    o += p.length;
  }
  return out;
};
const mix = (a: Float32Array, b: Float32Array) =>
  a.map((v, i) => v + (b[i] ?? 0));

// ---- 后端 visualizer.rs 的移植 ----
const fft = (re: Float64Array, im: Float64Array) => {
  const n = re.length;
  for (let i = 1, j = 0; i < n; i++) {
    let bit = n >> 1;
    for (; j & bit; bit >>= 1) j ^= bit;
    j ^= bit;
    if (i < j) {
      [re[i], re[j]] = [re[j], re[i]];
      [im[i], im[j]] = [im[j], im[i]];
    }
  }
  for (let len = 2; len <= n; len <<= 1) {
    const ang = (-2 * Math.PI) / len;
    for (let i = 0; i < n; i += len) {
      for (let k = 0; k < len / 2; k++) {
        const wr = Math.cos(ang * k),
          wi = Math.sin(ang * k);
        const ar = re[i + k + len / 2],
          ai = im[i + k + len / 2];
        const xr = ar * wr - ai * wi,
          xi = ar * wi + ai * wr;
        re[i + k + len / 2] = re[i + k] - xr;
        im[i + k + len / 2] = im[i + k] - xi;
        re[i + k] += xr;
        im[i + k] += xi;
      }
    }
  }
};

const ranges: [number, number][] = [];
for (let b = 0; b < BUCKETS; b++) {
  const ls = (b / BUCKETS) ** 2,
    le = ((b + 1) / BUCKETS) ** 2;
  const s = Math.floor(((400 + 3600 * ls) * WINDOW) / SR);
  let e = Math.floor(((400 + 3600 * le) * WINDOW) / SR);
  if (e <= s) e = s + 1;
  ranges.push([Math.min(s, WINDOW / 2), Math.min(e, WINDOW / 2)]);
}
const hann = Array.from(
  { length: WINDOW },
  (_, i) => 0.5 * (1 - Math.cos((2 * Math.PI * i) / WINDOW)),
);

const levelsOf = (w: Float32Array) => {
  const mean = w.reduce((s, v) => s + v, 0) / WINDOW;
  const re = new Float64Array(WINDOW),
    im = new Float64Array(WINDOW);
  for (let i = 0; i < WINDOW; i++) re[i] = (w[i] - mean) * hann[i];
  fft(re, im);
  const out = ranges.map(([s, e]) => {
    let p = 0;
    for (let k = s; k < e; k++) p += re[k] * re[k] + im[k] * im[k];
    const avg = p / (e - s);
    const d = avg > 1e-12 ? 20 * Math.log10(Math.sqrt(avg) / WINDOW) : -80;
    const norm = Math.max(0, Math.min(1, (d - DB_MIN) / (DB_MAX - DB_MIN)));
    return Math.max(0, Math.min(1, (norm * GAIN) ** CURVE));
  });
  for (let i = 1; i < out.length - 1; i++)
    out[i] = out[i] * 0.7 + out[i - 1] * 0.15 + out[i + 1] * 0.15;
  return out;
};

/** 按后端的节奏出 mic-level 事件：[毫秒, 16 个频段]。 */
const trace = (x: Float32Array) => {
  const frames: [number, number[]][] = [];
  let buf: number[] = [];
  let last = -1e9;
  for (let off = 0; off + CHUNK <= x.length; off += CHUNK) {
    buf.push(...x.subarray(off, off + CHUNK));
    if (buf.length < WINDOW) continue;
    const lv = levelsOf(Float32Array.from(buf.slice(0, WINDOW)));
    buf = [];
    const t = Math.round(((off + CHUNK) / SR) * 1000);
    if (t - last < 33) continue;
    last = t;
    frames.push([t, lv.map((v) => Math.round(v * 100) / 100)]);
  }
  return frames;
};

const NOISE_DB = -58; // 安静房间里笔记本麦克风的底噪
const SPEECH_DB = -24; // 正常距离说话
const LOUD_DB = -9; // 突然大声（凑近或喊）

const sentence = speak(
  "我们明天下午三点开会，你先把那个 pull request 合进 main，然后跑一下 unit test。",
);
const loudBit = speak("不对不对，先别合！");
const w1 = speak("好的");
const w2 = speak("等一下，我想想");
const w3 = speak("对，就这样发出去吧");

const withNoise = (x: Float32Array) =>
  mix(x, roomNoise(x.length / SR, NOISE_DB));

const scenarios = {
  quiet: withNoise(silence(5)),
  speech: withNoise(
    concat(silence(0.4), atLevel(sentence, SPEECH_DB), silence(0.6)),
  ),
  loud: withNoise(
    concat(
      silence(0.4),
      atLevel(sentence, SPEECH_DB).subarray(0, SR * 2.2),
      silence(0.15),
      atLevel(loudBit, LOUD_DB),
      silence(0.8),
    ),
  ),
  choppy: withNoise(
    concat(
      silence(0.4),
      atLevel(w1, SPEECH_DB),
      silence(1.1),
      atLevel(w2, SPEECH_DB - 4),
      silence(0.8),
      atLevel(w3, SPEECH_DB),
      silence(1.0),
    ),
  ),
};

const out: Record<
  string,
  { durationMs: number; frames: [number, number[]][] }
> = {};
for (const [name, x] of Object.entries(scenarios)) {
  const frames = trace(x);
  out[name] = { durationMs: Math.round((x.length / SR) * 1000), frames };
  const mean = frames.map(([, l]) => l.reduce((s, v) => s + v, 0) / l.length);
  console.log(
    name,
    `${frames.length} 帧`,
    `${(frames.length / (x.length / SR)) | 0} Hz`,
    `均值 min ${Math.min(...mean).toFixed(2)} max ${Math.max(...mean).toFixed(2)}`,
    `RMS ${db(rms(x)).toFixed(1)} dBFS`,
  );
}
writeFileSync(new URL("./traces.json", import.meta.url), JSON.stringify(out));
