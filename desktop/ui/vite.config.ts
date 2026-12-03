import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";

// 桌面外壳的选择页（PLAN §4.14）：产物给 Tauri 用，`frontendDist` 指向 ui/dist。
// Tauri 从 `tauri://localhost` 加载页面，所以资源路径必须是相对的（base "./"）。
//
// 网页（web/）也构建进同一个目录（app.html + app.js + app.css，PLAN §4.31），所以这里先构建、先清空
// 目录（`pnpm build` 的顺序），文件名用 chooser.*，两边不重名。单个 js + 单个 css、固定文件名：tauri.conf.json 的 CSP 是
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
        entryFileNames: "chooser.js",
        chunkFileNames: "chooser.js",
        assetFileNames: (asset) =>
          asset.names.some((name) => name.endsWith(".css")) ? "chooser.css" : "assets/chooser-[name][extname]",
      },
    },
  },
});
