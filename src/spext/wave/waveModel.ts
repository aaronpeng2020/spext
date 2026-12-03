// 波纹的纯逻辑：把后端的 mic-level（16 个频段、约 16 Hz）变成每一帧平滑的波形。
// 不依赖 DOM / Tauri，可以单独测（wave.test.ts）。
//
// - 事件之间按帧插值：每帧用指数缓动逼近最新的目标值，起音快、回落慢，所以 16 Hz 的
//   数据在 60 Hz 的画面上也是连续的，不会一帧一跳。
// - 整体音量决定振幅，频段的分布决定波形的形状（低频在中间、高频往两边）。
// - 安静时保留一点「呼吸」的静息幅度；后端停发事件超过 STALE_MS 就当作安静。
// - 录音、处理中、完成之间用一个混合系数过渡，不会突变。

export const BANDS = 16;

/** 多久没收到音量事件就当作安静（后端约 60 ms 一帧）。 */
export const STALE_MS = 250;

export const TUNING = {
  /** 音量上升 / 回落的时间常数（毫秒）。 */
  attackMs: 55,
  releaseMs: 170,
  /** 频段形状的时间常数，比音量慢一点，形状不会抖。 */
  bandAttackMs: 90,
  bandReleaseMs: 260,
  /** 录音 / 处理中 / 完成之间切换的时间常数。 */
  morphMs: 220,
  /** drive 到这个值时振幅到顶：正常说话的峰值在六成高度上下，突然大声接近满高。 */
  fullDrive: 0.75,
  /** 静息幅度（占半高），和呼吸周期。 */
  restAmp: 0.1,
  breathMs: 2600,
} as const;

/** 画面要表现的东西：跟着声音、处理中的流动、平静（完成 / 退回）。 */
export type WaveMotion = "voice" | "pulse" | "still";

export interface WaveState {
  /** 最新收到的频段（目标值）。 */
  target: number[];
  /** 平滑后的频段。 */
  bands: number[];
  /** 平滑后的整体音量 0～1。 */
  loud: number;
  /** 0 = 处理中流动，1 = 跟着声音；`still` 时两者都趋于 0。 */
  voiceMix: number;
  pulseMix: number;
  /** 波形相位（弧度），随时间前进，说话时走得快一点。 */
  phase: number;
  /** 累计时间（毫秒），给呼吸和流动用。 */
  time: number;
  /** 最近一次收到音量的时间（和 step 的 now 同一时钟）。 */
  lastPush: number;
}

export const createWaveState = (): WaveState => ({
  target: Array(BANDS).fill(0),
  bands: Array(BANDS).fill(0),
  loud: 0,
  voiceMix: 1,
  pulseMix: 0,
  phase: 0,
  time: 0,
  lastPush: -Infinity,
});

const clamp01 = (v: number) => (v < 0 ? 0 : v > 1 ? 1 : v);

/** 指数缓动：时间常数 tau 毫秒，和帧率无关。 */
export const ease = (
  current: number,
  target: number,
  dtMs: number,
  tauMs: number,
) =>
  tauMs <= 0
    ? target
    : current + (target - current) * (1 - Math.exp(-dtMs / tauMs));

/** 起音快、回落慢的缓动。 */
export const easeAsym = (
  current: number,
  target: number,
  dtMs: number,
  attackMs: number,
  releaseMs: number,
) => ease(current, target, dtMs, target > current ? attackMs : releaseMs);

/**
 * 一组频段的「响度」0～1：均值和最响的 4 个频段各占一半（窄带的声音也能推起来），
 * 再按 fullDrive 拉满，最后用 0.8 次方让小声也看得见。
 */
export const loudnessOf = (levels: readonly number[]): number => {
  if (levels.length === 0) return 0;
  const vals = levels.map((v) => clamp01(Number.isFinite(v) ? v : 0));
  const mean = vals.reduce((s, v) => s + v, 0) / vals.length;
  const top = [...vals].sort((a, b) => b - a).slice(0, 4);
  const topMean = top.reduce((s, v) => s + v, 0) / top.length;
  const drive = 0.5 * mean + 0.5 * topMean;
  return Math.pow(clamp01(drive / TUNING.fullDrive), 0.8);
};

/** 收到一次 mic-level。数据不规整（长度不对、NaN）也不出错。 */
export const pushLevels = (
  state: WaveState,
  levels: readonly number[],
  now: number,
) => {
  for (let i = 0; i < BANDS; i++) {
    const v = levels[i];
    state.target[i] = clamp01(
      typeof v === "number" && Number.isFinite(v) ? v : 0,
    );
  }
  state.lastPush = now;
};

/** 清零（新一次录音开始时）。 */
export const resetWave = (state: WaveState) => {
  state.target.fill(0);
  state.bands.fill(0);
  state.loud = 0;
  state.lastPush = -Infinity;
};

/**
 * 前进一帧。dtMs 会被限制在 0～100 ms：标签页切走再回来时不会一下跳很远。
 * reduced = 系统开了「减少动态效果」：不走相位、不呼吸、不流动，只跟音量。
 */
export const stepWave = (
  state: WaveState,
  dtMs: number,
  now: number,
  motion: WaveMotion,
  reduced = false,
) => {
  const dt = Math.max(0, Math.min(100, dtMs));
  state.time += dt;

  const stale = now - state.lastPush > STALE_MS;
  for (let i = 0; i < BANDS; i++) {
    const tgt = stale || motion !== "voice" ? 0 : state.target[i];
    state.bands[i] = easeAsym(
      state.bands[i],
      tgt,
      dt,
      TUNING.bandAttackMs,
      TUNING.bandReleaseMs,
    );
  }
  const loudTarget = stale || motion !== "voice" ? 0 : loudnessOf(state.target);
  state.loud = easeAsym(
    state.loud,
    loudTarget,
    dt,
    TUNING.attackMs,
    TUNING.releaseMs,
  );

  state.voiceMix = ease(
    state.voiceMix,
    motion === "voice" ? 1 : 0,
    dt,
    TUNING.morphMs,
  );
  state.pulseMix = ease(
    state.pulseMix,
    motion === "pulse" ? 1 : 0,
    dt,
    TUNING.morphMs,
  );

  if (!reduced) {
    // 相位速度：安静时慢慢飘，说话时快一些
    const speed = 0.0021 + 0.0042 * state.loud; // 弧度 / 毫秒
    state.phase = (state.phase + dt * speed) % (Math.PI * 200);
  }
};

/** 画面是否已经静止（减少动态效果时用来停掉动画循环）。 */
export const isSettled = (
  state: WaveState,
  motion: WaveMotion,
  now: number,
) => {
  const stale = now - state.lastPush > STALE_MS;
  const loudTarget = stale || motion !== "voice" ? 0 : loudnessOf(state.target);
  const mixOk =
    Math.abs(state.voiceMix - (motion === "voice" ? 1 : 0)) < 0.01 &&
    Math.abs(state.pulseMix - (motion === "pulse" ? 1 : 0)) < 0.01;
  return mixOk && Math.abs(state.loud - loudTarget) < 0.005;
};

/** 频段在 0～1 的位置上线性插值（d = 0 中间，d = 1 边缘）；只用前 12 个频段，语音能量主要在那里。 */
export const bandAt = (bands: readonly number[], d: number) => {
  const span = 11;
  const x = clamp01(d) * span;
  const i = Math.floor(x);
  const f = x - i;
  const a = bands[i] ?? 0;
  const b = bands[Math.min(i + 1, span)] ?? 0;
  return a + (b - a) * f;
};

export interface WaveLayer {
  /** 横向的波数（整条宽度里有几个周期）。 */
  cycles: number;
  /** 相位倍速（负数反向走）。 */
  speed: number;
  /** 相位偏移。 */
  offset: number;
  /** 振幅比例。 */
  amp: number;
}

export const LAYERS: readonly WaveLayer[] = [
  { cycles: 1.6, speed: 1, offset: 0, amp: 1 },
  { cycles: 2.3, speed: -0.75, offset: 1.9, amp: 0.72 },
  { cycles: 3.1, speed: 1.4, offset: 3.6, amp: 0.48 },
];

/** 两头收窄的窗：中间满幅、两端为 0。 */
export const taper = (u: number) => {
  const s = Math.sin(Math.PI * clamp01(u));
  return s * Math.sqrt(s);
};

/**
 * 某一层波形在 n 个采样点上的纵向偏移，单位是「半高」（-1～1）。
 * 振幅 = 窗 × max(静息, 音量 × 形状)，形状由频段分布决定；处理中时换成一个从左往右流动的小波包。
 */
export const sampleLayer = (
  state: WaveState,
  layer: WaveLayer,
  n: number,
  reduced = false,
): Float32Array => {
  const out = new Float32Array(n);
  const breath = reduced
    ? 1
    : 0.75 + 0.25 * Math.sin((2 * Math.PI * state.time) / TUNING.breathMs);
  const rest = TUNING.restAmp * breath;
  // 形状：频段相对最大值的分布，避免整体小的时候形状被放大
  let maxBand = 0;
  for (const v of state.bands) maxBand = Math.max(maxBand, v);
  const norm = maxBand > 0.05 ? 1 / maxBand : 0;
  // 处理中的波包位置：1.6 秒从左走到右
  const pulseCenter = ((state.time / 1600) % 1) * 1.5 - 0.25;

  for (let k = 0; k < n; k++) {
    const u = n === 1 ? 0.5 : k / (n - 1);
    const d = Math.abs(u - 0.5) * 2;
    const shape = norm ? 0.6 + 0.4 * bandAt(state.bands, d) * norm : 0.6;
    const voiceAmp = Math.max(rest, state.loud * shape);
    const g = (u - pulseCenter) / 0.16;
    const pulseAmp = reduced ? 0.08 : 0.06 + 0.42 * Math.exp(-g * g);
    const amp =
      taper(u) *
      layer.amp *
      (state.voiceMix * voiceAmp + state.pulseMix * pulseAmp);
    const theta =
      2 * Math.PI * layer.cycles * u + state.phase * layer.speed + layer.offset;
    out[k] = amp * Math.sin(theta);
  }
  return out;
};
