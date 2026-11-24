import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";

// 桌面外壳的第二个 Vite 入口（PLAN §4.14）：产物给 Tauri 用，`frontendDist` 指向 ui/dist。
// Tauri 从 `tauri://localhost` 加载页面，所以资源路径必须是相对的（base "./"）。
//
// 和 web/ 一样是单个 app.js + 单个 app.css、固定文件名：tauri.conf.json 的 CSP 是
// `default-src 'self'` / `script-src 'self'` / `style-src 'self'`，Vite 默认的
// modulepreload polyfill 会往 index.html 里插一段内联脚本，会被 CSP 拦掉。
export default defineConfig({
  root: import.meta.dirname,
  base: "./",
  plugins: [react()],
  build: {
    outDir: "dist",
    emptyOutDir: true,
    cssCodeSplit: false,
    modulePreload: { polyfill: false },
    // 单 chunk 是刻意的（CSP），不用为体积警告改结构。
    chunkSizeWarningLimit: 900,
    rolldownOptions: {
      output: {
        codeSplitting: false,
        entryFileNames: "app.js",
        chunkFileNames: "app.js",
        assetFileNames: (asset) =>
          asset.names.some((name) => name.endsWith(".css")) ? "app.css" : "assets/[name][extname]",
      },
    },
  },
});
