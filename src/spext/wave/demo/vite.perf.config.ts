// 只给 perf.ts 用：把演示的 frame.html 做一次生产构建（压缩、React 生产模式），
// 让测到的 CPU 接近发布包里的悬浮窗。产物放在 --outDir 指定的临时目录，不进发布包。
import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";
import { resolve } from "path";

const root = resolve(__dirname, "../../../..");

export default defineConfig({
  root,
  plugins: [react(), tailwindcss()],
  resolve: {
    alias: {
      "@": resolve(root, "src"),
      "@/bindings": resolve(root, "src/bindings.ts"),
    },
  },
  build: {
    rollupOptions: {
      input: { frame: resolve(__dirname, "frame.html") },
    },
  },
});
