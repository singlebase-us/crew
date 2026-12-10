// crew app 的页面产物（`desktop/ui/dist/`，PLAN §2「前端构建规则」、§4.9、§4.31）必须符合 CSP 与打包规则。
// 取代原来的 `tests/web_bundle.rs`（页面不再嵌进 crew）。产物不入库，所以不在 `web-test` 的纯函数集里：
// `make web-bundle-test` 先按需构建（`make check` 里有它），再跑这里。
//
// - 文件名固定：`app.html` / `app.js` / `app.css`（外壳的 `crew` 窗口加载 app.html）与选择页的
//   `index.html` / `chooser.js` / `chooser.css`，各只有一个 js；
// - CSP（`desktop/tauri.conf.json`）没有 `unsafe-inline`、`connect-src` 只有 IPC，所以产物里不能有内联
//   脚本、内联事件属性和 style 属性；
// - app.html 留着 Tauri 的 style nonce 占位符，每次加载时替换（`editor/nonce.ts` 读它）。

import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { test } from "node:test";

const root = new URL("../", import.meta.url);
const read = (path: string) => readFileSync(new URL(path, root), "utf8");
const DIST = "desktop/ui/dist/";
const APP_HTML = read(`${DIST}app.html`);
const APP_JS = read(`${DIST}app.js`);
const APP_CSS = read(`${DIST}app.css`);
const CHOOSER_HTML = read(`${DIST}index.html`);
const LICENSES = read("web/LICENSES.txt");

function inlineProblems(html: string): string[] {
  const found: string[] = [];
  for (const match of html.matchAll(/<script\b[^>]*>/gu)) {
    if (!/\bsrc=/u.test(match[0])) found.push(`inline script: ${match[0]}`);
  }
  for (const attr of ["onclick=", "onload=", "onerror=", " style="]) {
    if (html.includes(attr)) found.push(`inline attribute ${attr}`);
  }
  return found;
}

/**
 * 正式构建（lightningcss）把 `light-dark(A, B)` 降级成 `var(--lightningcss-light, A) var(--lightningcss-dark, B)`，
 * 这两个变量只生成在 CSS 里声明 `color-scheme` 的规则旁边。界面的明暗由 `theme/apply.ts` 写的
 * `<html data-theme>` 决定，所以 `:root[data-theme=dark|light]` 必须各有一条带对应变量的规则，否则
 * `--chrome`、logo 色这些值在产物里是无效值（ADR 0009 §3.11）。dev 服务器不降级，只有这里测得到。
 */
function lightDarkProblems(css: string): string[] {
  if (!css.includes("var(--lightningcss-")) return [];
  const found: string[] = [];
  for (const [scheme, on] of [
    ["dark", "--lightningcss-dark:initial"],
    ["light", "--lightningcss-light:initial"],
  ] as const) {
    const rule = new RegExp(`:root\\[data-theme=["']?${scheme}["']?\\]\\{([^}]*)\\}`, "u").exec(css);
    if (rule === null) found.push(`no :root[data-theme=${scheme}] rule`);
    else if (!rule[1]?.includes(on) || !rule[1].includes(`color-scheme:${scheme}`)) found.push(`:root[data-theme=${scheme}] lacks ${on} or color-scheme:${scheme}`);
  }
  return found;
}

test("lightDarkProblems needs both data-theme rules once light-dark() was lowered", () => {
  const lowered = ".a{fill:var(--lightningcss-light,#fff)var(--lightningcss-dark,#000)}";
  const dark = ":root[data-theme=dark]{--lightningcss-light: ;--lightningcss-dark:initial;color-scheme:dark}";
  const light = ":root[data-theme=light]{--lightningcss-light:initial;--lightningcss-dark: ;color-scheme:light}";
  assert.deepEqual(lightDarkProblems(lowered + dark + light), []);
  assert.deepEqual(lightDarkProblems(".a{color:red}"), [], "nothing lowered, nothing needed");
  assert.deepEqual(lightDarkProblems(lowered + dark), ["no :root[data-theme=light] rule"]);
  assert.deepEqual(lightDarkProblems(lowered), ["no :root[data-theme=dark] rule", "no :root[data-theme=light] rule"]);
  // 写成内联 colorScheme 的旧做法：规则还在，但只剩 color-scheme 以外的东西
  assert.deepEqual(lightDarkProblems(`${lowered}:root[data-theme=dark]{color:red}${light}`), [
    ":root[data-theme=dark] lacks --lightningcss-dark:initial or color-scheme:dark",
  ]);
});

test("app.css declares color-scheme per data-theme so lowered light-dark() works", () => {
  assert.ok(APP_CSS.includes("var(--lightningcss-"), "expected app.css to contain lowered light-dark() (update this test if the build target changed)");
  assert.deepEqual(lightDarkProblems(APP_CSS), []);
});

test("app.html loads the external app.js and app.css and has the React root", () => {
  assert.match(APP_HTML, /<script type="module"[^>]*src="\.\/app\.js"><\/script>/u);
  assert.match(APP_HTML, /<link rel="stylesheet"[^>]*href="\.\/app\.css">/u);
  assert.match(APP_HTML, /<div id="root"><\/div>/u);
  assert.match(CHOOSER_HTML, /src="\.\/chooser\.js"/u);
  assert.match(CHOOSER_HTML, /href="\.\/chooser\.css"/u);
});

test("the pages have no inline script or inline attributes", () => {
  assert.deepEqual(inlineProblems(APP_HTML), []);
  assert.deepEqual(inlineProblems(CHOOSER_HTML), []);
});

test("app.html keeps the Tauri style nonce slot", () => {
  assert.ok(APP_HTML.includes('<meta name="crew-style-nonce" content="__TAURI_STYLE_NONCE__">'), APP_HTML);
});

test("the dist has exactly one script per page", () => {
  const scripts = readdirSync(new URL(DIST, root)).filter((name) => name.endsWith(".js")).sort();
  assert.deepEqual(scripts, ["app.js", "chooser.js"]);
});

test("app.js bundles CodeMirror with the style nonce and Markdown highlighting", () => {
  assert.ok(APP_JS.includes("cm-editor"), "CodeMirror (PLAN §4.9) is missing from app.js");
  assert.ok(APP_JS.includes("crew-style-nonce"), "app.js must hand the style nonce to EditorView.cspNonce");
  assert.ok(APP_JS.includes("md-heading"), "the Markdown HighlightStyle is missing");
  assert.notEqual(APP_CSS.length, 0);
});

test("the app CSP allows no inline code and connects only to IPC", () => {
  const conf = JSON.parse(read("desktop/tauri.conf.json")) as { app: { security: { csp: string } } };
  const csp = conf.app.security.csp;
  assert.equal(csp.includes("unsafe-inline"), false, csp);
  assert.equal(csp.includes("unsafe-eval"), false, csp);
  assert.match(csp, /(^|; )connect-src ipc: http:\/\/ipc\.localhost(;|$)/u);
  assert.match(csp, /(^|; )script-src 'self'(;|$)/u);
  // 唯一经批准的放宽（用户 2026-12-09，crew-rs#327，PLAN §2「不放宽 CSP」下的例外）：`img-src` 多一个 `blob:`，给
  // 改动页的 SVG 预览（`<img src="blob:…">`）。只许这一项：`data:`、远程地址、`*` 一律不许。
  assert.match(csp, /(^|; )img-src 'self' blob:(;|$)/u);
});

test("LICENSES.txt covers the bundled packages, the flow libraries and the hand-written icons", () => {
  for (const pkg of ["react@", "react-dom@", "@codemirror/view@", "@lezer/markdown@", "@xyflow/react@", "@xyflow/system@", "@dagrejs/dagre@", "@xterm/xterm@"]) {
    assert.ok(LICENSES.includes(`==== ${pkg}`), `web/LICENSES.txt is missing ${pkg} (run make web after changing dependencies)`);
  }
  // 品牌图标不是 npm 包，模块图看不到；vite.config.ts 从 web/NOTICE-agent-icons.txt 接在文末。
  assert.ok(LICENSES.includes("==== 随源码带入的品牌图标（不在 npm 模块图里）===="), "web/LICENSES.txt is missing the hand-written agent icons (run make web)");
  // 整段 NOTICE 原样在里面：删短 NOTICE（比如丢了 MIT 正文）或改了 NOTICE 不重建都会红。
  const notice = read("web/NOTICE-agent-icons.txt").trimEnd();
  assert.ok(LICENSES.includes(notice), "web/LICENSES.txt does not carry web/NOTICE-agent-icons.txt verbatim (run make web)");
  assert.ok(LICENSES.includes("Copyright (c) 2023 LobeHub"), "the LobeHub MIT notice is missing from web/LICENSES.txt");
  assert.ok(LICENSES.includes("Copyright (c) 2026 Earendil Inc."), "the pi MIT notice is missing from web/LICENSES.txt");
});

test("the app bundle carries no development-only code", () => {
  // mock 模式（web/dev/mock）与它的开关只在 vite dev 里存在（docs/dev/frontend.md）。
  for (const marker of ["__CREW_MOCK_TAURI__", "__CREW_DEV__", "crew mock backend", "web/dev/mock"]) {
    assert.equal(APP_JS.includes(marker), false, `app.js contains ${marker}`);
  }
  assert.equal(APP_HTML.includes("/dev/mock/"), false, "app.html loads the mock backend");
});
