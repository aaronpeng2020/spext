// SPEXT 的「波纹」悬浮窗样式。Handy 的 RecordingOverlay 在样式为 wave 时把渲染交给它，
// 事件（show-overlay、recording-ready、overlay-notice、hide-overlay）仍由 RecordingOverlay 处理，
// 这里只多订阅 SPEXT 自己的 spext-overlay-done（已输入）和 mic-level（在 SpextWave 里）。
import { listen } from "@tauri-apps/api/event";
import React, { useEffect, useState, useSyncExternalStore } from "react";
import { useTranslation } from "react-i18next";
import { commands } from "@/bindings";
import type { Notice, OverlayStyle } from "@/bindings";
import { NoticeBadgeIcon } from "@/components/icons/NoticeBadgeIcon";
import { noticeDisplay } from "@/lib/notices";
import { prefersReducedMotion, SpextWave } from "./SpextWave";
import { targetLabel } from "@/spext/translate/languages";
import {
  motionFor,
  showsWave,
  TRANSLATION_FALLBACK_NOTICE,
  wavePhase,
  type HandyOverlayState,
  type WavePhase,
} from "./wavePhase";
import "./wave.css";
import { OnlineBadge } from "@/spext/asr/OnlineBadge";

// ---- 当前悬浮窗样式：RecordingOverlay 每次读设置时顺手告诉这里 ----
let overlayStyle: OverlayStyle | null = null;
const styleListeners = new Set<() => void>();

/** RecordingOverlay 读到设置后调用（show-overlay 时）。 */
export const noteOverlayStyle = (style: OverlayStyle | undefined) => {
  const next = style ?? null;
  if (next === overlayStyle) return;
  overlayStyle = next;
  styleListeners.forEach((l) => l());
};

/** 当前是不是波纹样式。 */
export const useWaveStyle = (): boolean =>
  useSyncExternalStore(
    (l) => {
      styleListeners.add(l);
      return () => styleListeners.delete(l);
    },
    () => overlayStyle === "wave",
  );

const useReducedMotion = () => {
  const [reduced, setReduced] = useState(prefersReducedMotion);
  useEffect(() => {
    if (typeof window.matchMedia !== "function") return;
    const mq = window.matchMedia("(prefers-reduced-motion: reduce)");
    const onChange = () => setReduced(mq.matches);
    if (typeof mq.addEventListener !== "function") return;
    mq.addEventListener("change", onChange);
    return () => mq.removeEventListener("change", onChange);
  }, []);
  return reduced;
};

interface WaveOverlayProps {
  state: HandyOverlayState;
  visible: boolean;
  captureReady: boolean;
  modeName: string | null;
  notice: Notice | null;
  position: "top" | "bottom";
  direction: "ltr" | "rtl";
}

const PHASE_LABEL: Record<WavePhase, string> = {
  arming: "spext.wave.arming",
  recording: "spext.wave.recording",
  transcribing: "spext.wave.transcribing",
  correcting: "spext.wave.correcting",
  done: "spext.wave.done",
  fallback: "spext.wave.fallback",
  notice: "",
};

const Glyph: React.FC<{ phase: WavePhase }> = ({ phase }) => {
  switch (phase) {
    case "done":
      return (
        <svg
          className="spw-glyph spw-check"
          viewBox="0 0 16 16"
          aria-hidden="true"
        >
          <circle cx="8" cy="8" r="8" fill="currentColor" />
          <path
            d="M4.6 8.3 L7 10.6 L11.4 5.8"
            fill="none"
            stroke="var(--color-background)"
            strokeWidth="1.9"
            strokeLinecap="round"
            strokeLinejoin="round"
          />
        </svg>
      );
    case "fallback":
      return (
        <svg className="spw-glyph" viewBox="0 0 16 16" aria-hidden="true">
          <circle cx="8" cy="8" r="8" fill="currentColor" />
          <path
            d="M10.8 11.2 V8.6 Q10.8 6.6 8.8 6.6 H5.2 M7.2 4.5 L5.1 6.6 L7.2 8.7"
            fill="none"
            stroke="var(--color-background)"
            strokeWidth="1.6"
            strokeLinecap="round"
            strokeLinejoin="round"
          />
        </svg>
      );
    case "transcribing":
    case "correcting":
      return <span className="spw-glyph spw-ring" aria-hidden="true" />;
    default:
      return <span className="spw-glyph spw-dot" aria-hidden="true" />;
  }
};

export const WaveOverlay: React.FC<WaveOverlayProps> = React.memo(
  ({ state, visible, captureReady, modeName, notice, position, direction }) => {
    const { t } = useTranslation();
    const reduced = useReducedMotion();
    const [done, setDone] = useState(false);
    // 语音 / 文字翻译时：目标语言和原文（识别引擎没有流式中间结果，松开后才有原文）
    const [translating, setTranslating] = useState<{
      target: string;
      source: string;
    } | null>(null);
    // 每次新录音换一个 key，让波形从零开始
    const [take, setTake] = useState(0);

    useEffect(() => {
      const pendingDone = listen("spext-overlay-done", () => setDone(true));
      const pendingShow = listen<string>("show-overlay", (event) => {
        setDone(false);
        setTranslating(null);
        if (event.payload === "recording") setTake((n) => n + 1);
      });
      const pendingTranslate = listen<{ target: string; source: string }>(
        "spext-overlay-translate",
        (event) => setTranslating(event.payload),
      );
      return () => {
        void pendingDone.then((u) => u());
        void pendingShow.then((u) => u());
        void pendingTranslate.then((u) => u());
      };
    }, []);

    const phase = wavePhase({
      state,
      captureReady,
      done,
      noticeCode: notice?.code ?? null,
    });
    const motion = motionFor(phase);
    const busy =
      phase === "recording" ||
      phase === "arming" ||
      phase === "transcribing" ||
      phase === "correcting";

    let label: string;
    if (phase === "notice" && notice) {
      label = t(noticeDisplay(notice.code).title);
    } else if ((phase === "recording" || phase === "arming") && modeName) {
      label = modeName;
    } else if (phase === "correcting" && translating) {
      label = t("spext.translate.overlay", {
        lang: targetLabel(t, translating.target),
        source: translating.source,
      });
    } else if (
      phase === "fallback" &&
      notice?.code === TRANSLATION_FALLBACK_NOTICE
    ) {
      label = t(noticeDisplay(notice.code).title);
    } else {
      label = t(PHASE_LABEL[phase]);
    }

    const dismiss =
      phase === "notice" || phase === "fallback"
        ? () => commands.dismissOverlayNotice()
        : undefined;

    return (
      <div
        dir={direction}
        className={`ov-stage ${position} spw-stage ${visible || notice ? "show" : ""}`}
      >
        <div
          className={`spw-pill phase-${phase} ${notice ? `level-${notice.level}` : ""} ${reduced ? "reduced" : ""}`}
          onClick={dismiss}
          role="status"
          aria-live="polite"
        >
          {showsWave(phase) ? (
            <>
              <div className="spw-l">
                <Glyph phase={phase} />
                <span className="spw-label">{label}</span>
              </div>
              <SpextWave
                key={take}
                motion={motion}
                colorKey={`${phase}`}
                reduced={reduced}
              />
              <div className="spw-r">
                <OnlineBadge />
                {busy && (
                  <button
                    className="sx"
                    aria-label="cancel"
                    onClick={() => commands.cancelOperation()}
                  >
                    <svg viewBox="0 0 16 16" aria-hidden="true">
                      <path
                        d="M4 4 L12 12 M12 4 L4 12"
                        stroke="currentColor"
                        strokeWidth="1.6"
                        strokeLinecap="round"
                      />
                    </svg>
                  </button>
                )}
              </div>
            </>
          ) : (
            <div className="spw-msg">
              {phase === "fallback" ? (
                <Glyph phase={phase} />
              ) : (
                <NoticeBadgeIcon className="spw-glyph" />
              )}
              <span className="spw-label">{label}</span>
            </div>
          )}
        </div>
      </div>
    );
  },
);
WaveOverlay.displayName = "WaveOverlay";
