#!/usr/bin/env node
// crew-verify 的网页驱动：一个常驻的 Playwright 会话 + 一次一个动作的客户端。
//
// 为什么常驻：一个用户流程是多步的（打开弹层 → 填表 → 提交 → 看提示），每个动作都新开浏览器
// 会丢弹层和焦点，只能靠重新导航碰运气。这里把页面留在 daemon 里，客户端每条命令是一个动作。
//
// 为什么不用 npm 依赖入库：playwright 是仓库外的工具。用 PLAYWRIGHT_DIR（包所在目录，例如
// .../node_modules/playwright）或 PLAYWRIGHT_PKG（模块名，默认解析）指定；CHROME 指定浏览器可执行文件。
// daemon 只绑 127.0.0.1，每个请求都要 X-Verify-Token；它是本 run 的私有进程，stop 会先发 /quit。

import http from "node:http";
import fs from "node:fs";
import path from "node:path";
import { spawn } from "node:child_process";
import { createRequire } from "node:module";
import crypto from "node:crypto";

const SELF = new URL(import.meta.url).pathname;
const RUN_DIR = process.env.RUN_DIR || "";
const URL_ = process.env.URL || "";
const EVIDENCE = process.env.EVIDENCE || (RUN_DIR ? path.join(RUN_DIR, "evidence") : "");
const WEB_ENV = RUN_DIR ? path.join(RUN_DIR, "web.env") : "";
// crew app 的页面产物（desktop/ui/dist，`make cli examples desktop/ui/dist/.built` 构建）。
const APP_DIST = process.env.APP_DIST || "";
// 测试替身里页面的来源：不存在的主机，请求全由 Playwright 的 route 从 APP_DIST 回。
const APP_ORIGIN = "http://crew-app.verify";
const APP_URL = `${APP_ORIGIN}/app.html`;
const DEFAULT_TIMEOUT = 10_000;

function die(msg, hint, code = 1) {
  process.stderr.write(`web: ${msg}\n提示：${hint}\n`);
  process.exit(code);
}
/** `WxH` → Playwright 的 viewport；给了但不合法就退出（宁可报错也不静默用默认值）。 */
/**
 * 浏览器上下文的外观（`web start` 前的环境变量）：COLOR_SCHEME 只收 light / dark，LOCALE 要是本机 Intl 认得的语言标签，
 * DPR 只收正数；不给时深色、中文、DPR 1。写错就退出，不静默回退——否则量出来的深色 / DPR 1 会被当成浅色 / DPR 2 的证据。
 */
function contextLook(env) {
  const scheme = env.COLOR_SCHEME || "dark";
  if (scheme !== "light" && scheme !== "dark") die(`COLOR_SCHEME 只能是 light 或 dark：${scheme}`, "例如 COLOR_SCHEME=light crew-verify web start");
  const locale = env.LOCALE || "zh-CN";
  let known = [];
  try {
    known = Intl.DateTimeFormat.supportedLocalesOf(locale);
  } catch {
    known = [];
  }
  if (known.length === 0) die(`LOCALE 不是认得的语言标签：${locale}`, "例如 LOCALE=en-US 或 LOCALE=zh-CN");
  const dpr = env.DPR ? Number(env.DPR) : 1;
  if (!(Number.isFinite(dpr) && dpr > 0)) die(`DPR 要是正数：${env.DPR}`, "例如 DPR=2");
  return { colorScheme: scheme, locale, deviceScaleFactor: dpr };
}

function sizeArg(value) {
  if (!value) return null;
  const m = /^(\d{2,5})x(\d{2,5})$/u.exec(String(value).trim());
  if (!m) die(`--size 要写成 宽x高：${value}`, "例如 --size 1280x800");
  return { width: Number(m[1]), height: Number(m[2]) };
}

function usage(code = 2) {
  process.stderr.write(`用法：crew-verify web <动作> [选项]

  start [--headless=false] [--size WxH]   起常驻浏览器会话（同一次 run 只起一个）；--size 改视口，默认 1400x900
  stop                       停掉会话
  open [--url URL|#路由] [--wait 选择器]   打开页面（默认 crew app 的 app.html；serve 地址或 #路由都换成替身里的页面）
  click --name NAME [--role ROLE] [--exact] [--in CSS] | --selector CSS [--pos x,y] [--mod Control,Shift]
  rightclick --selector CSS [--pos x,y]   右键点一下（测自定义右键菜单）
  dblclick --selector CSS [--pos x,y]     双击（测双击进编辑：两次真实 click，指针收尾照真实节奏）
  drag --from CSS --to CSS [--pos x,y]    把 --from 拖到 --to（HTML5 拖放；--pos 是落点在 --to 内的偏移）
  hover --selector CSS [--pos x,y]   把鼠标移到元素上（测悬停才出现的界面，例如协作图的消息线）
  fill --label 字段标签 --value 值 [--in 'dialog[open]'] | --selector CSS --value 值
  select --label 字段标签 --value 值 | --selector CSS --value 值
  type --selector CSS --value 文本 [--replace]   点击后输入（CodeMirror 用这个）
  press --key 键名
  wait --selector CSS | --text 子串 [--timeout 毫秒]

  --in CSS 把 --name/--label 的查找范围限制在某个容器里（例如 'dialog[open]'、'.skill-card'），
           页面上有同名按钮时用它消歧义。
  --pos x,y 在元素内部按偏移点一下（不传就是元素中心）。测「点编辑区下方的空白」这类
           位置相关行为时用它，不要自己算页面绝对坐标。
  --mod 键,… 点击时按住的修饰键（Control、Meta、Shift、Alt，逗号分隔），例如终端里 Ctrl+单击链接。
  text [--selector CSS]       打印可见文本（默认整页）
  aria [--selector CSS] [--out 文件]   打印 ARIA 快照，可同时写进证据目录
  toast                       打印 #toast-msg 的文本/class/role/hidden
  console                     打印页面 console error / pageerror（应为空）
  serve-events                替身收到并转给页面的每条 serve-event（{at, payload}，PLAN §4.35；数有没有自激）
  shot --out 文件 [--full]     截图；相对路径落在证据目录
  size --size WxH            改视口尺寸（测窄窗口、1280×800 与 760×640 的对照）
  eval --js '表达式'           逃生口：返回 JSON；优先用上面的稳定动作
  url                         打印当前地址（token 已遮掉）

  “证据目录” = crew-verify path --evidence；--out 相对路径按它解析。`);
  process.exit(code);
}

function resolvePlaywright() {
  const req = createRequire(import.meta.url);
  const tries = [];
  if (process.env.PLAYWRIGHT_PKG) tries.push(process.env.PLAYWRIGHT_PKG);
  if (process.env.PLAYWRIGHT_DIR) tries.push(process.env.PLAYWRIGHT_DIR);
  tries.push("playwright");
  for (const t of tries) {
    try {
      return req(t);
    } catch {
      /* 试下一个 */
    }
  }
  die("加载不了 playwright", `设置 PLAYWRIGHT_DIR=/path/to/node_modules/playwright（或 PLAYWRIGHT_PKG），不要往仓库里装 node_modules`);
}

function outPath(p) {
  const abs = path.isAbsolute(p) ? p : path.join(EVIDENCE, p);
  fs.mkdirSync(path.dirname(abs), { recursive: true });
  return abs;
}

// ---- 测试替身：假扮 crew app 的外壳（PLAN §4.31.1）----
//
// 页面只走 `window.__TAURI__`；这里把 `tauri-shim.js` 注入页面，命令交给 Node，再由 Node 带 token 请求本
// run 的 `crew serve` HTTP 调试口（Node 发的请求不带 Origin）。这是测试替身，不是浏览器支持：真 app 的
// 界面验证以 Windows 真机 + CDP 为准（SKILL.md「网页」）。

const MIME = { ".html": "text/html; charset=utf-8", ".js": "text/javascript; charset=utf-8", ".css": "text/css; charset=utf-8", ".png": "image/png", ".svg": "image/svg+xml", ".woff2": "font/woff2" };

/** 产品的 CSP（desktop/tauri.conf.json），style-src 加上这次的 nonce，同 Tauri 每次加载 app.html 时做的。 */
function appCsp(nonce) {
  const conf = JSON.parse(fs.readFileSync(path.join(APP_DIST, "..", "..", "tauri.conf.json"), "utf8"));
  const csp = String(conf?.app?.security?.csp || "default-src 'self'");
  return csp.includes("style-src")
    ? csp.replace(/style-src([^;]*)/u, (_m, rest) => `style-src${rest} 'nonce-${nonce}'`)
    : `${csp}; style-src 'self' 'nonce-${nonce}'`;
}

async function installShell(context, page, events, received) {
  const m = /^http:\/\/127\.0\.0\.1:(\d+)\/\?token=([0-9a-f]+)$/u.exec(URL_);
  if (!m) die("URL 不是 crew serve 打印的地址", "由 crew-verify web start 启动");
  if (!APP_DIST || !fs.existsSync(path.join(APP_DIST, "app.html"))) {
    die(`找不到 crew app 的页面产物：${APP_DIST}/app.html`, "先 make cli examples desktop/ui/dist/.built（crew-verify launch 默认会做）");
  }
  const base = `http://127.0.0.1:${m[1]}`;
  const serveToken = m[2];
  const headers = (extra = {}) => ({ "X-Crew-Token": serveToken, ...extra });

  await context.route(`${APP_ORIGIN}/**`, async (route) => {
    const url = new URL(route.request().url());
    const rel = path.normalize(decodeURIComponent(url.pathname === "/" ? "/app.html" : url.pathname)).replace(/^([/\\])+/u, "");
    const abs = path.join(APP_DIST, rel);
    if (!abs.startsWith(APP_DIST + path.sep) || !fs.existsSync(abs) || !fs.statSync(abs).isFile()) {
      await route.fulfill({ status: 404, body: "" });
      return;
    }
    const type = MIME[path.extname(abs)] || "application/octet-stream";
    if (path.extname(abs) !== ".html") {
      await route.fulfill({ status: 200, headers: { "content-type": type }, body: fs.readFileSync(abs) });
      return;
    }
    const nonce = crypto.randomBytes(16).toString("hex");
    const body = fs.readFileSync(abs, "utf8").replaceAll("__TAURI_STYLE_NONCE__", nonce);
    await route.fulfill({ status: 200, headers: { "content-type": type, "content-security-policy": appCsp(nonce) }, body });
  });

  // 每条终端流：一个到 serve 的 WebSocket；往页面送消息按顺序排队（evaluate 是异步的）。
  const streams = new Map();
  let nextStream = 1;
  const deliver = (stream, channel, kind, payload) => {
    stream.chain = stream.chain
      .then(() => page.evaluate(([id, k, p]) => window.__crewVerifyDeliver?.(id, k, p), [channel, kind, payload]))
      .catch(() => {});
  };

  const commands = {
    get_desktop: async () => {
      const meta = await (await fetch(`${base}/api/meta`, { headers: headers() })).json().catch(() => ({}));
      return { location: { kind: "native" }, frame: "none", api: meta.api ?? 0, build: meta.build ?? { version: "", commit: "" }, legacyCookie: null };
    },
    api: async ({ method, path: p, body, ifMatch }) => {
      if (!/^(GET|POST|PUT|DELETE)$/u.test(method) || !String(p).startsWith("/api/")) return { status: 400, etag: null, contentType: "application/json", body: '{"error":"bad api call","hint":"shim"}' };
      const extra = {};
      if (ifMatch !== undefined) extra["If-Match"] = ifMatch;
      if (body !== undefined) extra["Content-Type"] = "application/json";
      let r;
      try {
        r = await fetch(`${base}${p}`, { method, headers: headers(extra), body });
      } catch {
        return { status: 503, etag: null, contentType: "application/json", body: '{"error":"crew serve is not reachable","hint":"check the run with crew-verify doctor","backend":"stopped"}' };
      }
      if (r.status >= 400) events.push(`api ${r.status} ${method} ${p}`);
      return { status: r.status, etag: r.headers.get("ETag"), contentType: r.headers.get("Content-Type") ?? "", body: await r.text() };
    },
    term_open: async ({ path: p, onData, onEvent }) => {
      const id = nextStream++;
      const stream = { chain: Promise.resolve(), ws: null, opened: false, ended: false };
      streams.set(id, stream);
      const event = (e) => deliver(stream, onEvent.__channel, "event", e);
      const ws = new WebSocket(`ws://127.0.0.1:${m[1]}${p}`, { headers: headers() });
      ws.binaryType = "arraybuffer";
      stream.ws = ws;
      ws.addEventListener("message", (e) => {
        if (typeof e.data === "string") {
          if (!stream.opened) {
            stream.opened = true;
            const size = JSON.parse(e.data);
            event({ type: "size", cols: size.cols, rows: size.rows });
          }
          return;
        }
        deliver(stream, onData.__channel, "data", Buffer.from(e.data).toString("base64"));
      });
      ws.addEventListener("close", (e) => {
        if (stream.ended) return;
        stream.ended = true;
        if (!stream.opened) event({ type: "error", status: 0, error: `cannot open the terminal stream (${e.code})`, hint: "" });
        else event({ type: "closed", code: e.code, reason: e.reason });
      });
      return id;
    },
    term_input: async ({ id, data }) => streams.get(id)?.ws?.send(Uint8Array.from(data)),
    term_text: async ({ id, text }) => streams.get(id)?.ws?.send(text),
    // HTTP 调试口下 serve 自己按写出的字节给 hc 记 CREDIT（§4.26），这里不用转。
    term_ack: async () => null,
    term_close: async ({ id }) => {
      const stream = streams.get(id);
      streams.delete(id);
      if (stream !== undefined) {
        stream.ended = true;
        stream.ws?.close();
      }
      return null;
    },
    switch_location: async () => {
      events.push("switch_location (the shell would open the location picker)");
      return null;
    },
    set_ui_lang: async () => null,
  };

  // 员工变更事件（PLAN §4.35.6）：真外壳把 serve 的 EVENT 帧原样发成窗口事件 `serve-event`；替身连 HTTP 调试口的
  // `/api/events/ws`，每条文本帧照样发给页面，并记进 `received`（`web serve-events` 列出），用来数有没有自激。
  // 事件流意外断开算错，记进 `web console`。
  const stream = new WebSocket(`ws://127.0.0.1:${m[1]}/api/events/ws`, { headers: headers() });
  stream.addEventListener("message", (e) => {
    if (typeof e.data !== "string") return;
    received.push({ at: new Date().toISOString(), payload: e.data });
    page.evaluate(([p]) => window.__crewVerifyEmit?.("serve-event", p), [e.data]).catch(() => {});
  });
  stream.addEventListener("close", (e) => events.push(`serve-event stream closed (${e.code})`));

  await page.exposeFunction("__crewVerifyCall", async (command, argsJson) => {
    const fn = commands[command];
    if (fn === undefined) return JSON.stringify({ error: `command ${command} not allowed` });
    try {
      return JSON.stringify({ ok: (await fn(JSON.parse(argsJson))) ?? null });
    } catch (err) {
      return JSON.stringify({ error: String(err?.message ?? err) });
    }
  });
  await context.addInitScript({ path: path.join(path.dirname(SELF), "tauri-shim.js") });
}

/** `open --url`：`#…`、serve 地址（带 hash 也行）都换成替身里的页面地址。 */
function appUrl(u) {
  if (!u) return APP_URL;
  if (u.startsWith("#")) return APP_URL + u;
  if (u.startsWith("http://127.0.0.1:")) {
    const hash = u.indexOf("#");
    return hash < 0 ? APP_URL : APP_URL + u.slice(hash);
  }
  return u;
}

// ---- daemon ----
async function daemon() {
  if (!RUN_DIR || !URL_) die("daemon 缺 RUN_DIR/URL", "由 crew-verify web start 启动，不要手工运行 daemon");
  const { chromium } = resolvePlaywright();
  const launchOpts = { headless: process.env.HEADLESS !== "false" };
  if (process.env.CHROME) launchOpts.executablePath = process.env.CHROME;

  const browser = await chromium.launch(launchOpts);
  // 功能文件和句柄表的文案按中文写；网页按 navigator.languages 选语言（web/src/i18n/core.ts 的 detect），
  // 不设 locale 时无头 Chromium 报 en-US，首次打开就是英文界面。
  // 浅色、英文、高分屏要靠浏览器上下文换（替身里设置页的主题 / 语言要写 app.toml，`set_app_config` 不放行）：
  // COLOR_SCHEME=light、LOCALE=en-US、DPR=2，由 crew-verify web start 透传（`contextLook` 校验）。
  const context = await browser.newContext({
    viewport: sizeArg(process.env.SIZE) || { width: 1400, height: 900 },
    ...contextLook(process.env),
  });
  const page = await context.newPage();
  const events = [];
  page.on("console", (m) => {
    // 服务端没有 /favicon.ico，浏览器每次加载都会报一条 404；这是唯一允许的噪声。
    if (/favicon/.test(m.location()?.url || "")) return;
    if (m.type() === "error" || /Content Security Policy/i.test(m.text())) events.push(`console: ${m.text()}`);
  });
  page.on("pageerror", (e) => events.push(`pageerror: ${e.message}`));
  page.on("response", (r) => {
    if (r.status() >= 400 && !/favicon/.test(r.url())) events.push(`response ${r.status()} ${r.url().replace(/token=[^&]*/, "token=<redacted>")}`);
  });
  page.on("requestfailed", (r) => {
    if (!/favicon/.test(r.url())) events.push(`requestfailed ${r.url()}`);
  });
  page.on("dialog", async (d) => {
    events.push(`dialog(${d.type()}): ${d.message()}`);
    await d.accept().catch(() => {});
  });

  const serveEvents = [];
  await installShell(context, page, events, serveEvents);
  await page.goto(APP_URL, { waitUntil: "load" });
  await page.waitForSelector("#staff .row, #staff .note, main .empty, main .body", { timeout: DEFAULT_TIMEOUT });

  const token = crypto.randomBytes(16).toString("hex");

  const locator = (a) => {
    if (a.selector) return page.locator(a.selector);
    const root = a.in ? page.locator(a.in) : page;
    if (a.label) {
      // 弹层里的表单字段：label.field > span.lbl 是字段名，控件与它同级。
      return root.locator(`.field:has(> .lbl:text-is("${a.label}")) :is(input,textarea,select)`);
    }
    if (a.name) return root.getByRole(a.role || "button", a.exact ? { name: a.name, exact: true } : { name: a.name });
    die("这个动作需要 --selector、--label 或 --name", "用稳定句柄：data-name、字段标签、按钮/标签页的可访问名");
  };

  const posArg = (v) => {
    const [x, y] = String(v).split(",").map(Number);
    if (!Number.isFinite(x) || !Number.isFinite(y)) die(`--pos 要写成 x,y：${v}`, "例如 --pos 200,400（相对元素左上角）");
    return { x, y };
  };

  const modArg = (v) => {
    const mods = String(v).split(",").map((m) => m.trim());
    for (const m of mods) {
      if (!["Control", "Meta", "Shift", "Alt", "ControlOrMeta"].includes(m)) die(`--mod 不认 ${m}`, "可用 Control、Meta、Shift、Alt、ControlOrMeta，逗号分隔");
    }
    return mods;
  };

  async function act(a) {
    const timeout = Number(a.timeout || DEFAULT_TIMEOUT);
    switch (a.action) {
      case "open": {
        await page.goto(appUrl(a.url), { waitUntil: "load", timeout });
        await page.waitForSelector("#staff .row, #staff .note, main .empty, main .body", { timeout });
        return null;
      }
      case "click":
        // --pos 是元素内的偏移：用来点「文档下方的空白」这类只有位置能区分的地方。
        await locator(a).click({
          timeout,
          ...(a.pos ? { position: posArg(a.pos) } : {}),
          ...(a.mod ? { modifiers: modArg(a.mod) } : {}),
        });
        return null;
      case "rightclick":
        await locator(a).click({ button: "right", timeout, ...(a.pos ? { position: posArg(a.pos) } : {}) });
        return null;
      case "dblclick":
        // 真的按两次 click 走一遍（带 pointerdown / click 与悬停），不复用 dblclick 的合并事件：
        // 左栏双击进重命名时，前两下 click 会先打开终端并让焦点跑进终端，这个顺序正是要测的。
        await locator(a).dblclick({ timeout, ...(a.pos ? { position: posArg(a.pos) } : {}) });
        return null;
      case "drag": {
        // HTML5 拖放：Playwright 的 dragTo 会按真实鼠标事件走一遍（mousedown → mousemove → mouseup），
        // Chromium 因此派发 dragstart / dragover / drop，和用户拖一样。
        const from = a.from || die("drag 需要 --from", "例如 --from '#staff .row[data-name=\"bob\"]'");
        const to = a.to || die("drag 需要 --to", "落点用行选择器，例如 --to '#staff .row[data-name=\"alice\"]'");
        await page.locator(from).dragTo(page.locator(to), a.pos ? { targetPosition: posArg(a.pos), timeout } : { timeout });
        return null;
      }
      case "hover":
        await locator(a).hover(a.pos ? { position: posArg(a.pos), timeout } : { timeout });
        return null;
      case "fill":
        await locator(a).fill(String(a.value ?? ""), { timeout });
        return null;
      case "select":
        await locator(a).selectOption(String(a.value), { timeout });
        return null;
      case "type": {
        const l = locator(a);
        await l.click({ timeout });
        if (a.replace) await page.keyboard.press("ControlOrMeta+A");
        await page.keyboard.insertText(String(a.value ?? ""));
        return null;
      }
      case "press":
        await page.keyboard.press(a.key);
        return null;
      case "wait":
        if (a.selector) await page.waitForSelector(a.selector, { timeout });
        else await page.waitForFunction((t) => document.body.innerText.includes(t), a.text, { timeout });
        return null;
      case "text":
        return await locator(a.selector ? a : { selector: "body" }).innerText({ timeout });
      case "aria":
        return await locator(a.selector ? a : { selector: "body" }).ariaSnapshot({ timeout });
      case "size": {
        const next = sizeArg(a.size);
        if (next === null) die("size 需要 --size 宽x高", "例如 --size 760x640");
        await page.setViewportSize(next);
        return { ok: true, size: next };
      }
      case "shot": {
        const file = outPath(a.out || die("shot 需要 --out", "例如 --out hire/after.png"));
        await page.screenshot({ path: file, fullPage: Boolean(a.full) });
        return file;
      }
      case "toast":
        return await page.evaluate(() => {
          const el = document.querySelector("#toast");
          if (!el) return { missing: true };
          return {
            text: (document.querySelector("#toast-msg") || {}).textContent || "",
            className: el.className,
            role: el.getAttribute("role"),
            live: el.getAttribute("aria-live"),
            hidden: el.hidden,
          };
        });
      case "console":
        return events;
      case "serve-events":
        return serveEvents;
      case "eval":
        return await page.evaluate(a.js);
      case "url":
        return page.url().replace(/\?token=[^&]*/, "?token=<redacted>");
      default:
        die(`未知动作 ${a.action}`, "web --help 看可用动作");
    }
  }

  const server = http.createServer((req, res) => {
    const send = (code, obj) => {
      res.writeHead(code, { "Content-Type": "application/json", "Cache-Control": "no-store" });
      res.end(JSON.stringify(obj));
    };
    if (req.headers["x-verify-token"] !== token) return send(401, { error: "bad token" });
    if (req.url === "/quit") {
      send(200, { ok: true });
      setTimeout(() => { browser.close().finally(() => process.exit(0)); }, 50);
      return;
    }
    if (req.url !== "/act" || req.method !== "POST") return send(404, { error: "not found" });
    let body = "";
    req.on("data", (b) => { body += b; if (body.length > 1_000_000) req.destroy(); });
    req.on("end", async () => {
      let a;
      try { a = JSON.parse(body); } catch { return send(400, { error: "bad json" }); }
      try {
        send(200, { ok: true, result: await act(a) });
      } catch (e) {
        send(500, { ok: false, error: String(e && e.message ? e.message : e) });
      }
    });
  });
  await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
  const port = server.address().port;
  fs.writeFileSync(WEB_ENV, `WEB_PID=${process.pid}\nWEB_PORT=${port}\nWEB_TOKEN=${token}\n`, { mode: 0o600 });
  const shutdown = () => { browser.close().finally(() => process.exit(0)); };
  process.on("SIGTERM", shutdown);
  process.on("SIGINT", shutdown);
}

// ---- client ----
function readWebEnv() {
  if (!WEB_ENV || !fs.existsSync(WEB_ENV)) die("网页驱动没在跑", "先 crew-verify web start");
  const kv = Object.fromEntries(
    fs.readFileSync(WEB_ENV, "utf8").split("\n").filter(Boolean).map((l) => {
      const i = l.indexOf("=");
      return [l.slice(0, i), l.slice(i + 1)];
    }),
  );
  return kv;
}

async function call(env, action) {
  const res = await fetch(`http://127.0.0.1:${env.WEB_PORT}/act`, {
    method: "POST",
    headers: { "Content-Type": "application/json", "X-Verify-Token": env.WEB_TOKEN },
    body: JSON.stringify(action),
  });
  const data = await res.json().catch(() => ({ error: `HTTP ${res.status}` }));
  if (!res.ok || data.ok === false) die(data.error || `HTTP ${res.status}`, "上一条命令可能把页面停在了意料之外的状态；用 web url / web text 看现在在哪");
  return data.result;
}

function pidAlive(pid) {
  try { process.kill(pid, 0); return true; } catch { return false; }
}

async function client(argv) {
  const [sub, ...rest] = argv;
  if (!sub) usage();
  if (sub === "-h" || sub === "--help" || sub === "help") usage(0);

  if (sub === "start") {
    if (fs.existsSync(WEB_ENV)) {
      const env = readWebEnv();
      if (pidAlive(Number(env.WEB_PID))) {
        process.stdout.write(`已有一个网页驱动在跑（pid ${env.WEB_PID}）\n`);
        return;
      }
      fs.rmSync(WEB_ENV, { force: true });
    }
    const args = [];
    let headless = true;
    // 起 daemon 之前先校验，错误直接回到这里；daemon 里报错只会落进它的日志。
    contextLook(process.env);
    let size = process.env.SIZE || "";
    for (let i = 0; i < rest.length; i++) {
      if (rest[i] === "--headless=false") headless = false;
      else if (rest[i] === "--size") {
        size = rest[i + 1] ?? "";
        i += 1;
      } else args.push(rest[i]);
    }
    if (args.length) usage();
    // 视口在 daemon 启动时定（`size` 动作可以中途改），所以这里把它带进 daemon 的环境。
    if (size) sizeArg(size);
    const log = fs.openSync(path.join(RUN_DIR, "web.log"), "a");
    const child = spawn(process.execPath, [SELF, "daemon"], {
      detached: true,
      stdio: ["ignore", log, log],
      env: { ...process.env, HEADLESS: headless ? "true" : "false", SIZE: size },
    });
    child.unref();
    const deadline = Date.now() + 20_000;
    while (Date.now() < deadline) {
      if (fs.existsSync(WEB_ENV)) {
        const env = readWebEnv();
        if (pidAlive(Number(env.WEB_PID))) {
          process.stdout.write(`网页驱动已启动（pid ${env.WEB_PID}，127.0.0.1:${env.WEB_PORT}）\n`);
          return;
        }
      }
      await new Promise((r) => setTimeout(r, 100));
    }
    die("网页驱动 20 秒内没有就绪", `看 ${path.join(RUN_DIR, "web.log")} 的报错（常见：CHROME 路径不对、playwright 版本与浏览器不匹配）`);
  }

  if (sub === "stop") {
    if (!fs.existsSync(WEB_ENV)) {
      process.stdout.write("网页驱动没在跑\n");
      return;
    }
    const env = readWebEnv();
    const pid = Number(env.WEB_PID);
    try {
      await fetch(`http://127.0.0.1:${env.WEB_PORT}/quit`, { headers: { "X-Verify-Token": env.WEB_TOKEN } });
    } catch {
      /* 已经退出 */
    }
    for (let i = 0; i < 50 && pidAlive(pid); i++) await new Promise((r) => setTimeout(r, 100));
    if (pidAlive(pid)) {
      // 只杀自己记录的那个进程：cmdline 必须还是本文件。
      const cmd = fs.readFileSync(`/proc/${pid}/cmdline`, "utf8").replace(/\0/g, " ");
      if (!cmd.includes("web.mjs")) die(`pid ${pid} 已不是网页驱动，拒绝 kill`, "手工确认后删掉 web.env");
      process.kill(pid, "SIGKILL");
    }
    fs.rmSync(WEB_ENV, { force: true });
    process.stdout.write("网页驱动已停止\n");
    return;
  }

  const env = readWebEnv();
  if (!pidAlive(Number(env.WEB_PID))) die("网页驱动记录存在但进程已退出", "crew-verify web start 重新起一个；不要复用旧 web.env");

  const take = (name, { bool = false } = {}) => {
    const i = rest.indexOf(name);
    if (i < 0) return undefined;
    if (bool) { rest.splice(i, 1); return true; }
    const v = rest[i + 1];
    if (v === undefined) die(`${name} 需要值`, "看 web --help");
    rest.splice(i, 2);
    return v;
  };
  const a = { action: sub === "goto" ? "open" : sub };
  a.selector = take("--selector");
  a.in = take("--in");
  a.name = take("--name");
  a.role = take("--role");
  a.exact = take("--exact", { bool: true });
  a.label = take("--label");
  a.value = take("--value");
  a.key = take("--key");
  a.text = take("--text");
  a.url = take("--url");
  a.out = take("--out");
  a.full = take("--full", { bool: true });
  a.replace = take("--replace", { bool: true });
  a.js = take("--js");
  a.pos = take("--pos");
  a.from = take("--from");
  a.to = take("--to");
  a.mod = take("--mod");
  a.size = take("--size");
  const t = take("--timeout");
  if (t !== undefined) a.timeout = Number(t);
  if (rest.length) die(`多余的参数：${rest.join(" ")}`, "检查有没有把值拆成两个词；带空格的值要加引号");

  if (sub === "shot" && !a.out) die("shot 需要 --out", "例如 --out hire/after.png");
  const needHandle = new Set(["click", "fill", "select", "type"]);
  if (needHandle.has(sub) && !a.selector && !a.name && !a.label) die(`${sub} 需要 --selector / --name / --label`, "用稳定句柄，别用坐标或 tab 顺序");
  if (a.pos !== undefined && !["click", "hover", "rightclick", "dblclick", "drag"].includes(sub)) die("--pos 只用于 click / hover / rightclick / dblclick / drag", "其他动作请用 --selector / --label");
  if (a.mod !== undefined && sub !== "click") die("--mod 只用于 click", "按键组合用 press --key，例如 Control+Equal");
  if (a.pos !== undefined && !a.selector && sub !== "drag") die("--pos 需要配合 --selector", "偏移是相对元素算的");
  if ((sub === "fill" || sub === "select" || sub === "type") && a.value === undefined) die(`${sub} 需要 --value`, "看 web --help");
  if (sub === "wait" && !a.selector && !a.text) die("wait 需要 --selector 或 --text", "等可见状态，不要 sleep");
  if (sub === "eval" && !a.js) die("eval 需要 --js", "优先用稳定动作；eval 只用于读状态");

  const result = await call(env, a);
  if (sub === "aria" && a.out) {
    const file = outPath(a.out);
    fs.writeFileSync(file, result);
    process.stdout.write(`${file}\n`);
    return;
  }
  if (sub === "text" || sub === "aria") {
    process.stdout.write(String(result));
    if (!String(result).endsWith("\n")) process.stdout.write("\n");
    return;
  }
  if (result !== null && result !== undefined) process.stdout.write(`${JSON.stringify(result, null, 2)}\n`);
  else process.stdout.write("ok\n");
}

if (process.argv[2] === "daemon") {
  daemon().catch((e) => die(String(e && e.stack ? e.stack : e), "daemon 启动失败；看 web.log"));
} else {
  client(process.argv.slice(2)).catch((e) => die(String(e && e.message ? e.message : e), "看 web --help"));
}
