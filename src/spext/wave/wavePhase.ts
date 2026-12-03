// 波纹悬浮窗的状态：由 Handy 悬浮窗已有的状态（录音 / 识别 / 处理 / 提示）加上
// SPEXT 的「完成」事件推出来。纯函数，wave.test.ts 里测。
import type { WaveMotion } from "./waveModel";

/** Handy 悬浮窗的 show-overlay 状态（波纹样式下不会出现 streaming / live_notice）。 */
export type HandyOverlayState =
  | "recording"
  | "streaming"
  | "transcribing"
  | "processing"
  | "notice"
  | "live_notice";

export type WavePhase =
  | "arming" // 已开始录音，麦克风还没送来第一段声音
  | "recording" // 录音中
  | "transcribing" // 识别中
  | "correcting" // LLM 校正中
  | "done" // 已输入
  | "fallback" // 校正没成功，输入的是原文
  | "notice"; // 其他提示（Handy 的 notices）

export interface WavePhaseInput {
  state: HandyOverlayState;
  captureReady: boolean;
  /** 收到 spext-overlay-done 之后、下一次 show-overlay 之前为 true。 */
  done: boolean;
  /** 正在显示的提示的代码，没有为 null。 */
  noticeCode: string | null;
}

/** 校正（后处理）没成功、按原样粘贴时 Handy 发的提示。 */
export const FALLBACK_NOTICE = "PostProcessFailed";
/** 翻译没成功、粘贴了原文（M4）：和校正退回一样显示成「退回」。 */
export const TRANSLATION_FALLBACK_NOTICE = "TranslationFailed";

export const wavePhase = ({
  state,
  captureReady,
  done,
  noticeCode,
}: WavePhaseInput): WavePhase => {
  if (noticeCode && (state === "notice" || state === "live_notice")) {
    return noticeCode === FALLBACK_NOTICE ||
      noticeCode === TRANSLATION_FALLBACK_NOTICE
      ? "fallback"
      : "notice";
  }
  if (done) return "done";
  switch (state) {
    case "transcribing":
      return "transcribing";
    case "processing":
      return "correcting";
    case "recording":
    case "streaming":
      return captureReady ? "recording" : "arming";
    default:
      // 提示状态但提示已经清掉（淡出中）：保持安静的样子
      return "done";
  }
};

/** 每个状态下波形怎么动。 */
export const motionFor = (phase: WavePhase): WaveMotion => {
  switch (phase) {
    case "arming":
    case "recording":
      return "voice";
    case "transcribing":
    case "correcting":
      return "pulse";
    default:
      return "still";
  }
};

/** 这个状态是否显示波形（提示类状态显示文字）。 */
export const showsWave = (phase: WavePhase) =>
  phase !== "notice" && phase !== "fallback";
