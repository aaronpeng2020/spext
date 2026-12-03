// 波纹画布：自己订阅 mic-level，用 requestAnimationFrame 画，不经过 React 状态，
// 所以说话时不会每帧重渲染组件。组件卸载（悬浮窗隐藏）时动画循环和订阅一起停掉。
import { listen } from "@tauri-apps/api/event";
import React, { useEffect, useRef } from "react";
import {
  createWaveState,
  isSettled,
  LAYERS,
  pushLevels,
  sampleLayer,
  stepWave,
  type WaveMotion,
} from "./waveModel";

/** 每条曲线的采样点数，宽 100 多像素时足够圆滑。 */
const POINTS = 56;
/** 帧间隔下限：120 Hz 的屏幕上也只画 60 帧。 */
const MIN_FRAME_MS = 15;

const LAYER_STYLE = [
  { alpha: 1, width: 1.7 },
  { alpha: 0.5, width: 1.2 },
  { alpha: 0.3, width: 1 },
] as const;

export const prefersReducedMotion = () =>
  typeof window !== "undefined" &&
  typeof window.matchMedia === "function" &&
  window.matchMedia("(prefers-reduced-motion: reduce)").matches;

interface SpextWaveProps {
  motion: WaveMotion;
  /** 换状态时让画布重新读颜色。 */
  colorKey: string;
  reduced: boolean;
}

export const SpextWave: React.FC<SpextWaveProps> = React.memo(
  ({ motion, colorKey, reduced }) => {
    const canvasRef = useRef<HTMLCanvasElement>(null);
    const stateRef = useRef(createWaveState());
    const motionRef = useRef(motion);
    const colorRef = useRef("#888");
    const kickRef = useRef<() => void>(() => {});

    motionRef.current = motion;

    // 颜色来自 CSS（--spw-color），随状态和深浅色变化
    useEffect(() => {
      const canvas = canvasRef.current;
      if (!canvas) return;
      colorRef.current =
        getComputedStyle(canvas).getPropertyValue("--spw-color").trim() ||
        getComputedStyle(canvas).color;
      kickRef.current();
    }, [colorKey]);

    useEffect(() => {
      kickRef.current();
    }, [motion]);

    useEffect(() => {
      const canvas = canvasRef.current;
      if (!canvas) return;
      const ctx = canvas.getContext("2d");
      if (!ctx) return;
      const state = stateRef.current;

      let raf = 0;
      let last = performance.now();
      let lastDraw = 0;
      let w = 0;
      let h = 0;

      const resize = () => {
        const dpr = window.devicePixelRatio || 1;
        w = canvas.clientWidth;
        h = canvas.clientHeight;
        canvas.width = Math.max(1, Math.round(w * dpr));
        canvas.height = Math.max(1, Math.round(h * dpr));
        ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
      };
      resize();

      const draw = () => {
        ctx.clearRect(0, 0, w, h);
        const mid = h / 2;
        const half = h / 2 - 1.5;
        ctx.lineJoin = "round";
        ctx.lineCap = "round";
        ctx.strokeStyle = colorRef.current;
        ctx.fillStyle = colorRef.current;
        for (let li = LAYERS.length - 1; li >= 0; li--) {
          const ys = sampleLayer(state, LAYERS[li], POINTS, reduced);
          const style = LAYER_STYLE[li];
          ctx.beginPath();
          for (let k = 0; k < POINTS; k++) {
            const x = (k / (POINTS - 1)) * w;
            const y = mid - ys[k] * half;
            if (k === 0) ctx.moveTo(x, y);
            else ctx.lineTo(x, y);
          }
          if (li === 0) {
            // 主曲线下面铺一层很淡的填充，形成波瓣
            ctx.globalAlpha = 0.14;
            ctx.lineTo(w, mid);
            ctx.lineTo(0, mid);
            ctx.closePath();
            ctx.fill();
            ctx.beginPath();
            for (let k = 0; k < POINTS; k++) {
              const x = (k / (POINTS - 1)) * w;
              const y = mid - ys[k] * half;
              if (k === 0) ctx.moveTo(x, y);
              else ctx.lineTo(x, y);
            }
          }
          ctx.globalAlpha = style.alpha;
          ctx.lineWidth = style.width;
          ctx.stroke();
        }
        ctx.globalAlpha = 1;
      };

      const frame = (now: number) => {
        raf = 0;
        if (now - lastDraw < MIN_FRAME_MS) {
          raf = requestAnimationFrame(frame);
          return;
        }
        const dt = now - last;
        last = now;
        lastDraw = now;
        stepWave(state, dt, now, motionRef.current, reduced);
        draw();
        // 正常模式一直动（静息呼吸、流动）；减少动态效果时画面静止后就停，等下一次数据
        const keepGoing = !reduced || !isSettled(state, motionRef.current, now);
        if (keepGoing && !document.hidden) raf = requestAnimationFrame(frame);
      };

      const kick = () => {
        if (raf || document.hidden) return;
        last = performance.now() - MIN_FRAME_MS;
        lastDraw = 0;
        raf = requestAnimationFrame(frame);
      };
      kickRef.current = kick;
      kick();

      const onVisibility = () => {
        if (!document.hidden) kick();
      };
      document.addEventListener("visibilitychange", onVisibility);

      let disposed = false;
      const pending = listen<number[]>("mic-level", (event) => {
        if (disposed) return;
        pushLevels(state, event.payload, performance.now());
        kick();
      });

      return () => {
        disposed = true;
        cancelAnimationFrame(raf);
        raf = 0;
        kickRef.current = () => {};
        document.removeEventListener("visibilitychange", onVisibility);
        void pending.then((unlisten) => unlisten());
      };
    }, [reduced]);

    return <canvas ref={canvasRef} className="spw-wave" aria-hidden="true" />;
  },
);
SpextWave.displayName = "SpextWave";
