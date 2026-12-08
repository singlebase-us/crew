import { readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { defineConfig, type Plugin } from "vite";
import react from "@vitejs/plugin-react";

// 网页打进 crew app（PLAN §4.31）：产物写进桌面外壳的 `desktop/ui/dist`（`tauri.conf.json` 的
// `frontendDist`），与选择页同目录：app.html / app.js / app.css，固定文件名，外壳的 `crew` 窗口加载
// app.html。选择页先构建并清空目录（`pnpm build` 的顺序），这里不清空。资源路径相对（base "./"）：
// 页面从 `tauri://localhost` / `http://tauri.localhost` 加载。
//
// CSP 在 `tauri.conf.json`：产物里不能有内联脚本和 style 属性；`<style>` 要带 nonce，Tauri 每次加载
// app.html 时把 `__TAURI_STYLE_NONCE__` 换成随机数并加进 `style-src`（见 app.html 与 editor/nonce.ts）。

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
      // 随源码拷进来的品牌图标（web/NOTICE-agent-icons.txt）不在 npm 模块图里，单独接在文末：
      // 它和 npm 包一起进 app 的分发物，MIT 要求在分发时带上声明。
      const notice = readFileSync(join(import.meta.dirname, "NOTICE-agent-icons.txt"), "utf8").trimEnd();
      const parts = [
        "crew app 的网页（desktop/ui/dist/app.js）打包了下列 npm 包，各自的许可证原文如下；随源码带入的品牌图标见文末。\n",
      ];
      for (const e of entries) parts.push(`==== ${e.name}@${e.version}（${e.license}）====\n\n${e.text}\n`);
      parts.push(`==== 随源码带入的品牌图标（不在 npm 模块图里）====\n\n${notice}\n`);
      writeFileSync(join(import.meta.dirname, "LICENSES.txt"), parts.join("\n"));
    },
  };
}

const REPO = dirname(import.meta.dirname);

/**
 * 开发服务器里的选择页（docs/dev/frontend.md）：crew app 的开发版从 `devUrl` 加载全部页面，选择页
 * （`desktop/ui/index.html`）也要从这个 dev server 来。`/`、`/index.html` 回选择页的 html，入口脚本
 * 改成 `/@fs/<仓库>/desktop/ui/src/main.tsx`，照样热更新。只在 `vite dev` 里生效。
 */
function chooserDev(): Plugin {
  return {
    name: "crew-chooser-dev",
    apply: "serve",
    configureServer(server) {
      server.middlewares.use((req, res, next) => {
        const path = (req.url ?? "/").split("?")[0];
        if (path !== "/" && path !== "/index.html") {
          next();
          return;
        }
        const raw = readFileSync(join(REPO, "desktop/ui/index.html"), "utf8").replace(
          'src="/src/main.tsx"',
          `src="/@fs${join(REPO, "desktop/ui/src/main.tsx")}"`,
        );
        server
          .transformIndexHtml(req.url ?? "/", raw)
          .then((html) => {
            res.setHeader("Content-Type", "text/html; charset=utf-8");
            res.end(html);
          })
          .catch(next);
      });
    },
  };
}

/**
 * mock 模式（`CREW_MOCK=1`，docs/dev/frontend.md）：在 app.html 的入口脚本之前插入
 * `web/dev/mock/install.ts`，它装一份假的外壳，页面不需要 crew 与 hc。只在 `vite dev` 里生效，
 * 正式构建不经过这个插件（`web/bundle.test.ts` 断言产物里没有 mock）。
 */
function crewMock(): Plugin {
  return {
    name: "crew-mock",
    apply: "serve",
    transformIndexHtml: {
      order: "pre",
      handler(html, ctx) {
        if (process.env["CREW_MOCK"] !== "1" || !ctx.path.endsWith("app.html")) return html;
        return html.replace(
          '<script type="module" src="/src/main.tsx"></script>',
          '<script type="module" src="/dev/mock/install.ts"></script>\n<script type="module" src="/src/main.tsx"></script>',
        );
      },
    },
  };
}

export default defineConfig(({ command }) => ({
  root: import.meta.dirname,
  base: "./",
  plugins: [react(), licenses(), chooserDev(), crewMock()],
  // 开发专用代码的构建期开关（`web/src/env.d.ts`）：只有 `vite dev` 为真。
  define: { __CREW_DEV__: JSON.stringify(command === "serve") },
  server: {
    // crew app 的开发版（`tauri.dev.conf.json` 的 devUrl）连这个地址；WSL + Windows 时 Windows 经
    // localhost 转发连到 WSL 里的它。NAT 转发不通时用 CREW_DEV_HOST=0.0.0.0（见 docs/dev/frontend.md）。
    host: process.env["CREW_DEV_HOST"] ?? "127.0.0.1",
    port: 5173,
    strictPort: true,
    fs: { allow: [REPO] },
  },
  build: {
    outDir: "../desktop/ui/dist",
    emptyOutDir: false,
    // 一份 CSS，不做 code splitting
    cssCodeSplit: false,
    // 默认的 modulepreload polyfill 会往 index.html 里插一段内联脚本，CSP 会拦掉。
    modulePreload: { polyfill: false },
    // 单 chunk 是刻意的（CSP），不用为体积警告改结构。
    chunkSizeWarningLimit: 900,
    rolldownOptions: {
      input: join(import.meta.dirname, "app.html"),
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
}));
