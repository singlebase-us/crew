import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { defineConfig, type Plugin } from "vite";
import react from "@vitejs/plugin-react";

// 产物必须是固定文件名：`src/serve/` 用 include_str! 嵌入 dist 下的 index.html / app.js /
// app.css（PLAN §2）。CSP 是 `default-src 'self'`，所以产物里不能有内联脚本和 style 属性。
//
// 开发时 `/api` 代理到一个正在运行的 `crew serve`。serve 的 guard 要求 Host 是
// 127.0.0.1:<port>、写请求的 Origin 与 Host 同源，所以代理要改写 Host（changeOrigin）和 Origin。
const crewServe = process.env.CREW_SERVE ?? "http://127.0.0.1:7878";
const crewToken = process.env.CREW_TOKEN ?? "";

// 许可证文件名各家不一：LICENSE、LICENSE.md、LICENCE、LICENSE-MIT。
const LICENSE_FILES = ["LICENSE", "LICENSE.md", "LICENSE.txt", "LICENCE", "LICENSE-MIT"];

// 发包时没带 LICENSE 文件、源码头注释指向 monorepo 根目录 LICENSE 的包：用同一仓库里另一个
// 包带的那份原文。只列核实过的（源码头注释与 package.json 的 repository 都指向同一仓库），
// 其余缺 LICENSE 的包照样构建失败。
// - react-compiler-runtime（@xyflow/react 的依赖）：facebook/react 仓库，MIT，与 react 包的 LICENSE 同一份。
const LICENSE_FROM: Record<string, string> = { "react-compiler-runtime": "react" };

/**
 * 把打进产物的每个 npm 包的许可证原文写到 `web/LICENSES.txt`（PLAN §2）。
 *
 * 打包器会连版权注释一起删掉，而 MIT 要求随分发带上声明；包名从渲染后的 chunk 取，
 * 不会漏也不会多，改依赖后 `make web` 自动更新。产物入库、内容只取决于依赖，
 * 同一份 lockfile 生成的字节完全相同。
 */
function licenses(): Plugin {
  return {
    name: "crew-licenses",
    apply: "build",
    generateBundle(_options, bundle) {
      // 只算真正进了产物的模块：`getModuleIds()` 含被 tree-shaking 剪掉的（例如 lang-markdown
      // 顶层 import 的 lang-html），chunk.modules 才是渲染后的集合。
      // 模块 id 是解析后的真实路径，pnpm 的传递依赖在 .pnpm/<name>@<ver>/node_modules/<name>/ 下，
      // 顶层 node_modules 里没有，所以包的目录直接从 id 里切，而不是拼 root/node_modules/<name>。
      const dirs = new Map<string, string>();
      const ids = Object.values(bundle).flatMap((out) => (out.type === "chunk" ? Object.keys(out.modules) : []));
      for (const id of ids) {
        const at = id.lastIndexOf("node_modules/");
        if (at < 0) continue;
        const parts = id.slice(at + "node_modules/".length).split("/");
        const first = parts[0];
        if (first === undefined || first === "") continue;
        const name = first.startsWith("@") ? `${first}/${parts[1] ?? ""}` : first;
        dirs.set(name, `${id.slice(0, at)}node_modules/${name}`);
      }
      const entries = [...dirs.entries()].sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0)).map(([name, dir]) => {
        const meta = JSON.parse(readFileSync(join(dir, "package.json"), "utf8")) as {
          version: string;
          license?: string;
        };
        const from = LICENSE_FROM[name];
        const home = from === undefined ? dir : dirs.get(from);
        if (home === undefined) throw new Error(`${name} 的许可证要取自 ${from ?? "?"}，但 ${from ?? "?"} 不在产物里`);
        const file = LICENSE_FILES.map((f) => join(home, f)).find((f) => {
          try {
            readFileSync(f);
            return true;
          } catch {
            return false;
          }
        });
        if (file === undefined) throw new Error(`${name}@${meta.version} 没有 LICENSE 文件`);
        const text = readFileSync(file, "utf8").trimEnd();
        const note = from === undefined ? "" : `（包里没有 LICENSE 文件；源码声明许可证在 monorepo 根目录，原文取自同仓库的 ${from} 包）\n\n`;
        return { name, version: meta.version, license: meta.license ?? "?", text: note + text };
      });
      const parts = ["web/dist/app.js 打包了下列 npm 包，各自的许可证原文如下。\n"];
      for (const e of entries) parts.push(`==== ${e.name}@${e.version}（${e.license}）====\n\n${e.text}\n`);
      writeFileSync(join(import.meta.dirname, "LICENSES.txt"), parts.join("\n"));
    },
  };
}

export default defineConfig({
  root: import.meta.dirname,
  plugins: [react(), licenses()],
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
