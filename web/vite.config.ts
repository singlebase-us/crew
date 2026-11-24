import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";

// 产物必须是固定文件名：`src/serve/` 用 include_str! 嵌入 dist 下的 index.html / app.js /
// app.css（PLAN §2）。CSP 是 `default-src 'self'`，所以产物里不能有内联脚本和 style 属性。
//
// 开发时 `/api` 代理到一个正在运行的 `crew serve`。serve 的 guard 要求 Host 是
// 127.0.0.1:<port>、写请求的 Origin 与 Host 同源，所以代理要改写 Host（changeOrigin）和 Origin。
const crewServe = process.env.CREW_SERVE ?? "http://127.0.0.1:7878";
const crewToken = process.env.CREW_TOKEN ?? "";

export default defineConfig({
  root: import.meta.dirname,
  plugins: [react()],
  build: {
    outDir: "dist",
    emptyOutDir: true,
    // 一份 CSS，不做 code splitting
    cssCodeSplit: false,
    // 默认的 modulepreload polyfill 会往 index.html 里插一段内联脚本，CSP 会拦掉。
    modulePreload: { polyfill: false },
    // 单 chunk 是刻意的（CSP + include_str!），不用为体积警告改结构。
    chunkSizeWarningLimit: 900,
    rolldownOptions: {
      output: {
        // 单 chunk：动态 import 也内联，避免出现第二个 js 文件
        codeSplitting: false,
        entryFileNames: "app.js",
        chunkFileNames: "app.js",
        assetFileNames: (asset) =>
          asset.names.some((name) => name.endsWith(".css")) ? "app.css" : "assets/[name][extname]",
      },
    },
  },
  server: {
    port: 5173,
    strictPort: true,
    proxy: {
      "/api": {
        target: crewServe,
        changeOrigin: true,
        headers: crewToken ? { "X-Crew-Token": crewToken } : {},
        configure: (proxy) => {
          proxy.on("proxyReq", (req) => {
            req.setHeader("origin", crewServe);
          });
        },
      },
    },
  },
});
