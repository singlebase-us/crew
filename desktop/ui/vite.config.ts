import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";

// 桌面外壳的第二个 Vite 入口（PLAN §4.14）：产物给 Tauri 用，`frontendDist` 指向 ui/dist。
// Tauri 从 `tauri://localhost` 加载页面，所以资源路径必须是相对的（base "./"）。
export default defineConfig({
  root: import.meta.dirname,
  base: "./",
  plugins: [react()],
  build: {
    outDir: "dist",
    emptyOutDir: true,
  },
});
