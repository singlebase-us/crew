# 构建：前端产物怎么进二进制

PLAN §4.14。网页（`web/`）与桌面选择页（`desktop/ui/`）是 React + TypeScript，由 Vite 打包；产物不入库，编译 crew 需要 Node + pnpm。

```mermaid
flowchart LR
    SRC["web/src/*.tsx<br/>desktop/ui/src/*"] -->|"make web<br/>pnpm install --frozen-lockfile + vite build"| DIST["web/dist/<br/>index.html · app.js · app.css<br/>（固定文件名，单 chunk）"]
    DIST -->|"build.rs 检查存在<br/>缺失则报「先跑 make web」"| INC["include_str!<br/>src/serve/reply.rs"]
    INC --> BIN["crew 二进制"]
    BIN -->|"GET / · /app.js · /app.css<br/>127.0.0.1 + token"| BROWSER["浏览器"]
    DIST2["desktop/ui/dist/"] -->|"tauri.conf.json<br/>frontendDist"| SHELL["crew-desktop 外壳<br/>WebView"]
    SRC --> DIST2
```

两条约束：**CSP 不放宽**（`default-src 'self'`，产物里没有内联脚本与行内样式属性，CodeMirror 的样式靠 serve 每次响应生成的 nonce），**主 crate 不加依赖**（`src/serve/` 只是 `include_str!` 三个文件，不引入 JS 运行时）。

验证：`git clean -xdf web desktop/ui` 后 `make check` 从零通过；`tests/web_bundle.rs` 检查产物形态；`tests/serve_api.rs` 的 `app_js_served_with_js_content_type` 检查响应头与内容；`docs/PLAN.md` §4.14 的验收清单。
