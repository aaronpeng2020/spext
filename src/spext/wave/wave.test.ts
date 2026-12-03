// 波纹的纯逻辑（插值、缓动、状态机）的断言：bun run test:spext 会跑它。
import assert from "node:assert/strict";
import type { TFunction } from "i18next";
import traces from "./demo/traces.json";
import {
  BANDS,
  createWaveState,
  ease,
  isSettled,
  LAYERS,
  loudnessOf,
  pushLevels,
  sampleLayer,
  STALE_MS,
  stepWave,
  TUNING,
  type WaveMotion,
} from "./waveModel";
import {
  FALLBACK_NOTICE,
  motionFor,
  showsWave,
  TRANSLATION_FALLBACK_NOTICE,
  wavePhase,
} from "./wavePhase";
import { withWaveOption } from "./styleOption";

const FRAME = 1000 / 60;
const loudLevels = Array(BANDS).fill(0.8);

/** 跑 ms 毫秒，每帧 dt；返回每帧的 loud。 */
const run = (
  s = createWaveState(),
  ms: number,
  dt = FRAME,
  motion: WaveMotion = "voice",
  start = 0,
  reduced = false,
) => {
  const out: number[] = [];
  for (let t = start + dt; t <= start + ms + 1e-6; t += dt) {
    stepWave(s, dt, t, motion, reduced);
    out.push(s.loud);
  }
  return out;
};

// ---- 缓动和帧率无关 ----
{
  let a = 0;
  let b = 0;
  for (let i = 0; i < 6; i++) a = ease(a, 1, 1000 / 60, 100);
  for (let i = 0; i < 12; i++) b = ease(b, 1, 1000 / 120, 100);
  assert.ok(Math.abs(a - b) < 1e-9, "60 Hz 和 120 Hz 走同样的时间，结果一样");
  assert.equal(ease(0.3, 1, 16, 0), 1);
}

// ---- 一次音量事件：多帧平滑升起，不是一帧跳到位 ----
{
  const s = createWaveState();
  pushLevels(s, loudLevels, 0);
  const target = loudnessOf(loudLevels);
  const loud = run(s, STALE_MS - 20, FRAME, "voice", 0);
  assert.ok(
    loud[0] > 0 && loud[0] < target * 0.4,
    `第一帧只走一部分：${loud[0]}`,
  );
  for (let i = 1; i < loud.length; i++)
    assert.ok(loud[i] >= loud[i - 1] - 1e-9);
  // 事件约 60 ms 一次，期间一直有数据：200 ms 后接近目标
  const s2 = createWaveState();
  const vals: number[] = [];
  for (let t = FRAME; t <= 240; t += FRAME) {
    if (Math.floor(t / 60) !== Math.floor((t - FRAME) / 60))
      pushLevels(s2, loudLevels, t);
    stepWave(s2, FRAME, t, "voice");
    vals.push(s2.loud);
  }
  assert.ok(
    vals[vals.length - 1] > target * 0.95,
    `持续说话时到达目标：${vals[vals.length - 1]}`,
  );
}

// ---- 回落比起音慢 ----
{
  const up = createWaveState();
  pushLevels(up, loudLevels, 0);
  stepWave(up, 50, 50, "voice");
  const rise = up.loud;
  const down = createWaveState();
  down.loud = loudnessOf(loudLevels);
  pushLevels(down, Array(BANDS).fill(0), 0);
  stepWave(down, 50, 50, "voice");
  const fall = loudnessOf(loudLevels) - down.loud;
  assert.ok(rise > fall, `起音 ${rise} 应快于回落 ${fall}`);
}

// ---- 后端停发事件：超过 STALE_MS 后回到安静 ----
{
  const s = createWaveState();
  pushLevels(s, loudLevels, 0);
  run(s, STALE_MS - 20, FRAME, "voice", 0);
  const held = s.loud;
  assert.ok(held > 0.5, "没过期前保持说话的幅度");
  run(s, 1500, FRAME, "voice", STALE_MS);
  assert.ok(s.loud < 0.01, `过期后回落到安静：${s.loud}`);
}

// ---- 不规整的数据不出错 ----
{
  const s = createWaveState();
  pushLevels(s, [NaN, -1, 2, Infinity] as number[], 0);
  assert.deepEqual(s.target.slice(0, 4), [0, 0, 1, 0]);
  assert.equal(s.target.length, BANDS);
  assert.equal(loudnessOf([]), 0);
  run(s, 100);
  const ys = sampleLayer(s, LAYERS[0], 32);
  assert.ok(ys.every((y) => Number.isFinite(y) && Math.abs(y) <= 1));
  // 一帧隔了很久（切走再回来）：dt 被限制，不会跳
  const before = s.phase;
  stepWave(s, 60_000, 60_200, "voice");
  assert.ok(s.phase - before < 1, "长间隔只按 100 ms 算");
}

// ---- 用模拟数据（演示页的 traces.json，按后端的算法和节奏生成）跑一遍 ----
type Trace = { durationMs: number; frames: [number, number[]][] };
const simulate = (name: string, dt = FRAME) => {
  const tr = (traces as unknown as Record<string, Trace>)[name];
  const s = createWaveState();
  const peaks: number[] = [];
  let i = 0;
  for (let t = 0; t < tr.durationMs; t += dt) {
    while (i < tr.frames.length && tr.frames[i][0] <= t)
      pushLevels(s, tr.frames[i++][1], t);
    stepWave(s, dt, t, "voice");
    const ys = sampleLayer(s, LAYERS[0], 56);
    peaks.push(Math.max(...Array.from(ys, Math.abs)));
  }
  const sorted = [...peaks].sort((a, b) => a - b);
  const maxStep = Math.max(
    ...peaks.slice(1).map((p, k) => Math.abs(p - peaks[k])),
  );
  return {
    peaks,
    p90: sorted[Math.floor(0.9 * (sorted.length - 1))],
    max: sorted[sorted.length - 1],
    maxStep,
  };
};
{
  const quiet = simulate("quiet");
  const speech = simulate("speech");
  const loud = simulate("loud");
  const choppy = simulate("choppy");
  // 安静：只有静息的呼吸，幅度很小但不是死线
  assert.ok(
    quiet.max <= TUNING.restAmp + 1e-6 && quiet.max > 0.03,
    `安静 ${quiet.max}`,
  );
  // 说话时幅度明显，大声更大
  assert.ok(speech.p90 > 0.45, `正常说话 p90 ${speech.p90}`);
  assert.ok(
    loud.max > speech.max + 0.1,
    `大声 ${loud.max} 应明显大于正常 ${speech.max}`,
  );
  assert.ok(loud.max <= 1);
  // 断续说话：句子之间回到安静
  const tail = choppy.peaks.slice(-30);
  assert.ok(Math.max(...tail) < 0.15, `停顿时回落 ${Math.max(...tail)}`);
  // 顺滑：60 Hz 下每帧峰值变化有上限（数据 16 Hz 一跳，画面不跟着跳）
  for (const r of [speech, loud, choppy])
    assert.ok(r.maxStep < 0.2, `每帧变化 ${r.maxStep}`);
  // 120 Hz 的屏幕上和 60 Hz 观感一致
  const fast = simulate("speech", 1000 / 120);
  assert.ok(Math.abs(fast.p90 - speech.p90) < 0.05);
}

// ---- 录音 → 处理中：形状逐渐过渡 ----
{
  const s = createWaveState();
  run(s, 300, FRAME, "voice");
  stepWave(s, FRAME, 400, "pulse");
  assert.ok(s.voiceMix > 0.8 && s.pulseMix < 0.2, "切换后第一帧只变一点");
  run(s, 1500, FRAME, "pulse", 400);
  assert.ok(s.voiceMix < 0.01 && s.pulseMix > 0.99);
  // 处理中：有流动（不同时刻波包位置不同）
  const a = sampleLayer(s, LAYERS[0], 40);
  run(s, 400, FRAME, "pulse", 1900);
  const b = sampleLayer(s, LAYERS[0], 40);
  assert.ok(
    a.some((v, k) => Math.abs(v - b[k]) > 0.05),
    "波包在移动",
  );
  // 完成：渐渐变平
  run(s, 1500, FRAME, "still", 2300);
  assert.ok(
    Math.max(...Array.from(sampleLayer(s, LAYERS[0], 40), Math.abs)) < 0.01,
  );
}

// ---- 减少动态效果：相位不走、没有呼吸，静止后动画可以停 ----
{
  const s = createWaveState();
  pushLevels(s, loudLevels, 0);
  run(s, 200, FRAME, "voice", 0, true);
  assert.equal(s.phase, 0);
  assert.ok(!isSettled(s, "voice", 200) || s.loud > 0.5);
  run(s, 2000, FRAME, "voice", 200, true);
  assert.ok(isSettled(s, "voice", 2200), "没有新数据后画面静止");
  const r1 = sampleLayer(s, LAYERS[0], 20, true);
  run(s, 1000, FRAME, "voice", 2200, true);
  const r2 = sampleLayer(s, LAYERS[0], 20, true);
  assert.deepEqual(Array.from(r1), Array.from(r2), "静止时画面不变");
}

// ---- 状态机 ----
{
  const base = { captureReady: true, done: false, noticeCode: null };
  assert.equal(
    wavePhase({ ...base, state: "recording", captureReady: false }),
    "arming",
  );
  assert.equal(wavePhase({ ...base, state: "recording" }), "recording");
  assert.equal(wavePhase({ ...base, state: "transcribing" }), "transcribing");
  assert.equal(wavePhase({ ...base, state: "processing" }), "correcting");
  assert.equal(wavePhase({ ...base, state: "processing", done: true }), "done");
  assert.equal(
    wavePhase({ ...base, state: "notice", noticeCode: FALLBACK_NOTICE }),
    "fallback",
  );
  assert.equal(
    wavePhase({
      ...base,
      state: "notice",
      noticeCode: TRANSLATION_FALLBACK_NOTICE,
    }),
    "fallback",
  );
  assert.equal(
    wavePhase({ ...base, state: "notice", noticeCode: "TranscriptionFailed" }),
    "notice",
  );
  // 提示优先于「已输入」；提示代码还在但状态已回到录音（新会话）时按录音算
  assert.equal(
    wavePhase({
      ...base,
      state: "notice",
      done: true,
      noticeCode: FALLBACK_NOTICE,
    }),
    "fallback",
  );
  assert.equal(
    wavePhase({ ...base, state: "recording", noticeCode: FALLBACK_NOTICE }),
    "recording",
  );
  assert.equal(motionFor("recording"), "voice");
  assert.equal(motionFor("arming"), "voice");
  assert.equal(motionFor("transcribing"), "pulse");
  assert.equal(motionFor("correcting"), "pulse");
  assert.equal(motionFor("done"), "still");
  assert.equal(showsWave("fallback"), false);
  assert.equal(showsWave("notice"), false);
  assert.equal(showsWave("correcting"), true);
}

// ---- 设置里的样式选项：「波纹」在「无」后面，只加一次 ----
{
  const t = ((k: string) => k) as unknown as TFunction;
  const opts = [
    { value: "none", label: "n" },
    { value: "minimal", label: "m" },
    { value: "live", label: "l" },
  ];
  const withWave = withWaveOption(opts, t);
  assert.deepEqual(
    withWave.map((o) => o.value),
    ["none", "wave", "minimal", "live"],
  );
  assert.equal(withWaveOption(withWave, t).length, 4);
}

console.log("wave tests passed");
