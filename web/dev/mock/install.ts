// mock 模式的入口（开发专用）：`CREW_MOCK=1 pnpm dev` 时由 web/vite.config.ts 的 `crewMock` 插件注入 app.html，
// 在页面脚本之前运行。它装一份假的外壳 `globalThis.__CREW_MOCK_TAURI__`（形状同 `web/src/api/ipc.ts` 里的
// `TauriGlobal`），`ipc.ts` 只在开发构建（`__CREW_DEV__`）里认它：`/api/*` 交给 `backend.ts`，终端回显键入。
//
// 浏览器里直接打开、或在 crew app 的开发版里（窗口按钮仍走真外壳）都能用；正式构建里没有这些代码。
//
// 地址栏参数（复现与时序有关的问题用，默认都关）：
// - `mockDelay=<毫秒>`：每个 `/api/*` 请求晚这么久才回，像真外壳经 IPC 去 crew serve 那样要几帧。
// - `mockReplay=<行数>`：终端一接上就像 hc attach 那样重放历史——开头是 hc 的复位前导（含 DECSTR 与
//   `ESC[?2026l`），再清屏、画这么多行历史和提示符，切成 16 KiB 一段、每段隔 `mockChunkMs`（默认 4）毫秒送到，
//   一次重放会跨好几帧（真 app 里经 stdio、外壳和 IPC 送到时就是这样）。
// - `mockCjk=<行数>`：接上之后像一个一直在输出的程序那样，每 16 毫秒送 4 行随机的彩色中文，共这么多行（每个终端
//   一个固定种子，可重复），用来把 WebGL 字形图集填到合并（PLAN §4.26「WebGL 字形图集合并后重传贴图」）。
//   不走重放：重放包在一次同步输出里，只画最后一屏，填不满图集。`mockCjkBatch=<行数>` 改每次送的行数（默认 4）：
//   `mockCjkFrom=<行号>`：前面的行照样生成（随机数序列不变）但不送。两者配合（只一次送最后一屏）截出来的是
//   同一批字在图集没合并过时的画面，用来和逐批送满的结果逐像素比。
// - `mockAppToml=none|broken|bad-field|keys`：假的 app.toml 状态（文件不存在 / 语法错 / 坏值 + 不认识的键 /
//   带一张 `[keys]`：改键、解绑、坏值、不认识的 id、固定行，PLAN §4.39），截设置页横幅用；默认是一份能读的文件。
// - `mockAppEdit=theme|broken|keys`：2 秒后模拟「别处把文件改了」（改主题 / 改成语法错 / `[keys]` 里把帮助
//   改成 F1）并发 `app-config-changed`，试运行中刷新用（页面自己的写入不发这个事件）。
// - `mockBoot=<毫秒>`：像外壳冷启动 WSL 那样，开窗后这么久 serve 才连上，期间页面画骨架屏（PLAN §4.12「启动」）；
//   `mockBoot=hold` 一直连不上（截骨架屏用），`mockBoot=fail` 直接失败（截失败屏用，「重试」后 1 秒连上）。
// - `mockHc=…`、`mockHcFail=…`、`mockHcHold=1`、`mockHcLatest=…`：herdr-core 的状态与安装（假的 `/api/hc*`），见 `hc.ts`。
// - `mockFlow=1|live|10|30|idle30`：协作图改版 demo 的场景（节点、边动画、工作时长），见 `flow.ts`。
// - `mockSkew=<毫秒>`：两个轮询人为错相；见下面的 `SKEW_MS`。
// - `mockChanges=1`：worktree 改动（crew-rs#327）；不启用时接口回 404。

// 演示模式（`?demo=…`）必须第一个导入：它要在别的模块求值之前把虚拟时钟装上。
import { DEMO, demoAttachStream, demoDetachStream } from "./demo.ts";
import type { WireRequest } from "../../src/api/wire.ts";
import type { AppConfigError, AppConfigView, Op } from "../../src/api/appConfig.ts";
import { applyOps } from "../../src/prefs/appToml.ts";
import { handle } from "./backend.ts";
import { greeting } from "./data.ts";
import { handleHc, setHcEmitter } from "./hc.ts";

interface MockChannel<T> {
  onmessage: (message: T) => void;
}

class Channel<T> implements MockChannel<T> {
  onmessage: (message: T) => void = () => {};
}

interface Stream {
  data: MockChannel<ArrayBuffer>;
  event: MockChannel<unknown>;
}

const streams = new Map<number, Stream>();
let nextStream = 1;
const encoder = new TextEncoder();
const later = (fn: () => void) => setTimeout(fn, 0);
const knobs = new URLSearchParams(globalThis.location?.search ?? "");
const knob = (name: string, fallback: number): number => {
  const value = Number(knobs.get(name) ?? fallback);
  return Number.isFinite(value) && value >= 0 ? value : fallback;
};
const API_DELAY_MS = knob("mockDelay", 0);
/**
 * `mockSkew=<毫秒>`：`/api/instances` 比 `/api/flow/graph` 晚这么多才回，两个 3 秒轮询因此人为错相。左栏、面板
 * 标题栏走 `/api/instances`，协作图走 `/api/flow/graph`；修好之前同一个 agent 会一边已绿、一边还蓝
 * （用户 2026-12-10）。`backend.ts` 里 `mockSkew` 同时让 carol 每 6 秒翻一次状态，两边按同一个钟算。
 */
const SKEW_MS = knob("mockSkew", 0);
const REPLAY_LINES = knob("mockReplay", 0);
const CHUNK_MS = knob("mockChunkMs", 4);
const CJK_LINES = knob("mockCjk", 0);
const CJK_BATCH = Math.max(1, knob("mockCjkBatch", 4));
const CJK_FROM = knob("mockCjkFrom", 0);
const BOOT = knobs.get("mockBoot");
const UPDATE = knobs.get("mockUpdate") ?? "latest";
const UPDATE_WSL = UPDATE === "running" || UPDATE === "failed" || UPDATE === "success" || UPDATE === "restart";
let appUpdateRunning = false;
let updateJob: null | { phase: string; log: string[]; result: unknown } = null;

/**
 * 假的 app.toml（§4.36.5 的 `get_app_config` / `set_app_config`）：外壳那两条命令的内存版。
 *
 * 四处照真外壳（`desktop/src/appfile.rs`）而不是图省事：
 * - 写入前先看 ops 的结构，再看文件能否解析；结构规则照 `ops_from_json` + `check` + `check_value`
 *   （操作数、字段数、路径段数、`location`、null / 表 / 超长字符串 / 数组项），文案带 `operation {i}`。
 * - 内容没变就不写、revision 也不动（真外壳比的是写回后的 TOML 文本，这里比 JSON 文本）。
 * - 页面自己写入**不发** `app-config-changed`（§4.36.5：外壳自己的写入不发事件）；
 *   要模拟「别处把文件改了」，用地址栏的 `mockAppEdit` —— 这才走事件那条路。
 * - 中间层不是表、叶子本身是表都拒绝（同 `appfile::set` / `remove`）。
 */
const APP_PATH = "/home/you/.config/dev.herdrcrew.desktop/app.toml";
const MOCK_APP = knobs.get("mockAppToml");
const MOCK_APP_EDIT = knobs.get("mockAppEdit");
const APP_STATES: Record<string, { doc: Record<string, unknown> | null; error: AppConfigError | null }> = {
  none: { doc: {}, error: null },
  broken: { doc: null, error: { line: 4, column: 12, message: "invalid string\nexpected `=`" } },
  "bad-field": {
    doc: { ui: { theme: "dark", colour: 1 }, terminal: { font_size: "big", scrollback: 20000 } },
    error: null,
  },
  good: { doc: { ui: { theme: "system" }, terminal: { font_size: 14 } }, error: null },
  dark: { doc: { ui: { theme: "dark" }, terminal: { font_size: 14 } }, error: null },
  light: { doc: { ui: { theme: "light" }, terminal: { font_size: 14 } }, error: null },
  keys: {
    doc: {
      ui: { theme: "system" },
      keys: { new_shell_tab: "mod+alt+t", focus_pane_3: [], zoom_reset: [], help: "ctrl+", not_a_command: "f1", terminal_copy: "mod+c" },
    },
    error: null,
  },
};
const appState = APP_STATES[MOCK_APP ?? "good"] ?? APP_STATES.good!;
let appDoc: Record<string, unknown> | null = appState.doc;
let appError: AppConfigError | null = appState.error;
let appExists = MOCK_APP !== "none";
let appRevision = 1;
function appView(): AppConfigView {
  return { path: APP_PATH, revision: appRevision, exists: appExists, doc: appDoc, error: appError };
}

/** `set_app_config` 的拒绝形状（§4.36.5：reject 一个 `Problem`，同 `retry_start`）。 */
function appRefused(message: string, hint: string): {
  message: string;
  hint: string;
  stderr: string[];
  open_advanced: boolean;
} {
  return { message, hint, stderr: [], open_advanced: false };
}

/** 同 `appfile::syntax_problem` 的文案：页面拿它当 toast，用户照着行号去改。 */
function appSyntaxProblem(error: AppConfigError): unknown {
  const at = error.line === null ? "" : ` at line ${error.line}, column ${error.column ?? 0}`;
  return appRefused(
    error.line === null ? `cannot read app.toml: ${error.message}; nothing was written` : `app.toml has a syntax error${at}; nothing was written`,
    "fix the file or delete it, then change the setting again",
  );
}

const MAX_OPS = 64;
const MAX_DEPTH = 4;
const MAX_KEY = 64;
const MAX_STRING = 4096;
const MAX_ARRAY = 256;
// 同 Rust 的 `char::is_control`：C0、DEL 与 U+0080–U+009F。
const CONTROL = /[\u0000-\u001f\u007f-\u009f]/u;

/**
 * 页面能写什么（同 `appfile::ops_from_json` + `check` + `check_value`）。结构不对是页面自己的 bug，
 * 文案照真外壳：`operation {i}: …`。
 */
function checkOps(value: unknown): Op[] {
  const refuse = (reason: string): never => {
    throw appRefused(
      `set_app_config: ${reason}; nothing was written`,
      "this is a bug in the crew page; app.toml is unchanged",
    );
  };
  if (!Array.isArray(value)) return refuse("ops must be an array");
  if (value.length === 0) return refuse("expected 1 to 64 operations, got 0");
  if (value.length > MAX_OPS) return refuse(`expected 1 to ${MAX_OPS} operations, got ${value.length}`);
  const ops: Op[] = [];
  for (const [index, raw] of value.entries()) {
    const bad = (what: string): never => refuse(`operation ${index}: ${what}`);
    if (typeof raw !== "object" || raw === null || Array.isArray(raw)) return bad("not an object");
    const entry = raw as Record<string, unknown>;
    const path = entry.path;
    if (!Array.isArray(path) || path.some((segment) => typeof segment !== "string")) {
      return bad("path must be an array of strings");
    }
    const names = path as string[];
    const kind = entry.op;
    const fields = Object.keys(entry).length;
    if (kind === "set" && fields !== 3) return bad("unexpected fields");
    if (kind === "remove" && fields !== 2) return bad("unexpected fields");
    if (kind !== "set" && kind !== "remove") return bad("op must be set or remove");
    if (names.length < 1 || names.length > MAX_DEPTH) return bad(`the path must have 1 to ${MAX_DEPTH} keys`);
    for (const [at, name] of names.entries()) {
      const chars = [...name].length;
      if (chars < 1 || chars > MAX_KEY || CONTROL.test(name)) {
        return bad(`key ${JSON.stringify(name)} must be 1 to ${MAX_KEY} characters without control characters`);
      }
      if (at === 0 && name === "location") {
        return bad("[location] belongs to the shell; pick the run location in the chooser");
      }
    }
    if (kind === "remove") {
      ops.push({ op: "remove", path: names });
      continue;
    }
    const reason = valueProblem(entry.value);
    if (reason !== null) return bad(reason);
    ops.push({ op: "set", path: names, value: entry.value });
  }
  return ops;
}

function valueProblem(value: unknown, top = true): string | null {
  if (value === null || value === undefined) return "a value cannot be null or an object";
  if (Array.isArray(value)) {
    if (!top) return "an array may only hold strings, numbers and booleans";
    if (value.length > MAX_ARRAY) return `an array may not exceed ${MAX_ARRAY} items`;
    for (const item of value) {
      const reason = valueProblem(item, false);
      if (reason !== null) return reason;
    }
    return null;
  }
  if (typeof value === "object") return "a value cannot be null or an object";
  if (typeof value === "string" && utf8(value) > MAX_STRING) {
    return `a string may not exceed ${MAX_STRING} bytes`;
  }
  return null;
}

function utf8(text: string): number {
  return new TextEncoder().encode(text).length;
}

/**
 * 同 `appfile::set` / `remove`：路径中间的段是被写过的标量就拒绝，叶子本身是表也拒绝；
 * `remove` 遇到不存在的键或不是表的中间层算成功。
 */
function checkTables(doc: Record<string, unknown>, ops: readonly Op[]): void {
  const problem = (reason: string): unknown =>
    appRefused(
      `set_app_config: ${reason}; nothing was written`,
      "this is a bug in the crew page; app.toml is unchanged",
    );
  const isTable = (value: unknown): value is Record<string, unknown> =>
    typeof value === "object" && value !== null && !Array.isArray(value);
  for (const [index, op] of ops.entries()) {
    const dotted = op.path.join(".");
    let at: Record<string, unknown> = doc;
    let stopped = false;
    for (const [depth, segment] of op.path.slice(0, -1).entries()) {
      const next = at[segment];
      if (next === undefined) {
        stopped = true;
        break;
      }
      if (!isTable(next)) {
        if (op.op === "remove") {
          stopped = true;
          break;
        }
        throw problem(`operation ${index}: ${op.path.slice(0, depth + 1).join(".")} is not a table`);
      }
      at = next;
    }
    if (stopped) continue;
    const leaf = op.path[op.path.length - 1]!;
    if (isTable(at[leaf])) {
      throw problem(
        `operation ${index}: ${dotted} is a table; only single values can be ${op.op === "set" ? "set" : "removed"}`,
      );
    }
  }
}

// 模拟「别处把文件改了」（外壳的文件监听，PLAN §4.36.5 的 `app-config-changed`）：只有这条路发事件。
if (MOCK_APP_EDIT !== null) {
  setTimeout(() => {
    if (MOCK_APP_EDIT === "broken") {
      appDoc = null;
      appError = { line: 4, column: 12, message: "invalid string\nexpected `=`" };
    } else if (MOCK_APP_EDIT === "keys") {
      appDoc = { ...(appDoc ?? {}), keys: { ...((appDoc?.keys as Record<string, unknown>) ?? {}), help: "f1" } };
    } else {
      appDoc = { ...(appDoc ?? {}), ui: { ...((appDoc?.ui as Record<string, unknown>) ?? {}), theme: "dark" } };
    }
    appRevision += 1;
    emit("app-config-changed");
  }, 2000);
}

/** 假外壳的连接状态（`get_backend`）与订阅者（`backend-state`）。 */
const MOCK_WSL = { kind: "wsl", distro: "Ubuntu" };
let backend: unknown =
  BOOT === null ? { phase: "ready", location: UPDATE_WSL ? MOCK_WSL : { kind: "native" } } : { phase: "connecting", location: MOCK_WSL, restart: false };
const listeners = new Map<string, Set<(raw: unknown) => void>>();
/** 同 Tauri：处理函数收到 `{ payload }`（`serve-event` 的载荷是 EVENT 帧的原文）。 */
function emit(event: string, payload: unknown = null): void {
  for (const handler of listeners.get(event) ?? []) handler({ payload });
}
setHcEmitter(() => emit("serve-event", '{"topic":"hc"}'));
function setBackend(next: unknown): void {
  backend = next;
  emit("backend-state");
}
const MOCK_FAILURE = {
  phase: "failed",
  location: MOCK_WSL,
  problem: {
    message: UPDATE === "app-old" ? "crew serve speaks api 9, this app speaks api 8" : "crew serve speaks api 8, this app speaks api 9",
    hint: UPDATE === "app-old" ? "update the crew app" : "update crew in the distribution, then press Retry",
    stderr: ["crew-desktop: starting WSL (Ubuntu)", "crew-desktop: using /home/you/.cargo/bin/crew (Found)"],
    open_advanced: false,
    ...((UPDATE === "app-old" || UPDATE === "serve-old") ? { apiMismatch: { appApi: UPDATE === "app-old" ? 8 : 9, serveApi: UPDATE === "app-old" ? 9 : 8, serveVersion: "1.1.0" } } : {}),
  },
};
function connectAfter(ms: number): void {
  setBackend({ phase: "connecting", location: MOCK_WSL, restart: false });
  setTimeout(() => setBackend({ phase: "ready", location: MOCK_WSL }), ms);
}
if (BOOT === "fail") setTimeout(() => setBackend(MOCK_FAILURE), 0);
else if (BOOT !== null && BOOT !== "hold") connectAfter(knob("mockBoot", 0));
/** hc attach 重放开头的复位前导（照真实 hc 0.1.22 的字节，节选）：取消粘贴 / 鼠标 / 同步输出等模式，回主屏、清屏。 */
const HC_PREAMBLE = "\x18\x1b[!p\x1b[?2026l\x1b[?1000l\x1b[?1006l\x1b[?2004l\x1b[?1049l\x1b[H\x1b[2J";
const CHUNK_BYTES = 16 * 1024;

/** 像 hc attach 那样重放：前导 + 历史 + 提示符，切段、隔一会儿送一段。 */
function replay(stream: Stream, address: string): void {
  let text = HC_PREAMBLE;
  for (let line = 1; line <= REPLAY_LINES; line += 1) {
    text += `history ${address} line ${line} ${"·".repeat(48)}\r\n`;
  }
  text += greeting(address);
  const bytes = encoder.encode(text);
  let offset = 0;
  const next = () => {
    if (!streams.has(streamIdOf(stream)) || offset >= bytes.length) return;
    const piece = bytes.slice(offset, offset + CHUNK_BYTES);
    offset += CHUNK_BYTES;
    stream.data.onmessage(piece.buffer);
    setTimeout(next, CHUNK_MS);
  };
  next();
}

/** 线性同余：同一个种子给同一串数（复现要可重复）。 */
function seeded(seed: number): () => number {
  let state = seed >>> 0;
  return () => {
    state = (Math.imul(state, 1664525) + 1013904223) >>> 0;
    return state / 2 ** 32;
  };
}

/** 一行 36 个随机 CJK 统一汉字，7 种前景色、三成加粗，偶尔夹一个英文字母。 */
function cjkLine(random: () => number): string {
  let text = "";
  for (let i = 0; i < 36; i += 1) {
    const bold = random() < 0.3 ? "1;" : "";
    text += `\x1b[${bold}${31 + Math.floor(random() * 7)}m${String.fromCodePoint(0x4e00 + Math.floor(random() * 0x5000))}`;
    if (random() < 0.2) text += String.fromCharCode(0x41 + Math.floor(random() * 26));
  }
  return `${text}\x1b[0m\r\n`;
}

/** `mockCjk`：每 16 毫秒 `CJK_BATCH` 行彩色中文，直到送满 `CJK_LINES` 行或连接关了。 */
function floodCjk(stream: Stream, address: string): void {
  const random = seeded([...address].reduce((sum, char) => Math.imul(sum, 31) + char.charCodeAt(0), 7));
  let sent = 0;
  for (; sent < CJK_FROM && sent < CJK_LINES; sent += 1) cjkLine(random);
  const next = () => {
    if (!streams.has(streamIdOf(stream)) || sent >= CJK_LINES) return;
    let text = "";
    for (let i = 0; i < CJK_BATCH && sent < CJK_LINES; i += 1, sent += 1) text += cjkLine(random);
    send(stream, text);
    setTimeout(next, 16);
  };
  next();
}

function streamIdOf(stream: Stream): number {
  for (const [id, entry] of streams) if (entry === stream) return id;
  return -1;
}

function send(stream: Stream, text: string): void {
  const bytes = encoder.encode(text);
  stream.data.onmessage(bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength));
}

/** 键入的字节 → 回显：回车换行，退格擦掉一格，其余原样。 */
function echo(bytes: number[]): string {
  let out = "";
  for (const b of bytes) {
    if (b === 0x0d) out += "\r\n$ ";
    else if (b === 0x7f) out += "\b \b";
    else out += String.fromCharCode(b);
  }
  return out;
}

const realShell = (): boolean => typeof (globalThis as { __TAURI__?: unknown }).__TAURI__ === "object";

async function invoke(command: string, args: Record<string, unknown> = {}): Promise<unknown> {
  switch (command) {
    case "api": {
      const request = args as unknown as WireRequest;
      const skew = SKEW_MS > 0 && request.path.startsWith("/api/instances") ? SKEW_MS : 0;
      const delay = API_DELAY_MS + skew;
      if (delay > 0) await new Promise((resolve) => setTimeout(resolve, delay));
      const reply = (value: unknown) => ({ status: 200, etag: null, contentType: "application/json", body: JSON.stringify(value) });
      if (request.path === "/api/update/latest" && UPDATE === "check-fail") {
        return { status: 502, etag: null, contentType: "application/json", body: JSON.stringify({ error: "cannot fetch the release manifest: curl exited with code 22", hint: "the release is not public yet, or the version does not exist" }) };
      }
      if (request.path === "/api/update/latest") return reply({ current: "1.0.0", latest: UPDATE === "latest" ? "1.0.0" : "1.1.0", newer: UPDATE !== "latest", notes_url: "https://example.com/releases", notes: UPDATE === "long-notes" ? "### Added\n" + "- A long release note explains an improvement with `crew update` and a continuation\n  that should wrap naturally across the available width.\n".repeat(100) : "### Added\n- Run `crew update` to update.\n  This continuation wraps naturally.\n- **Safer links:** [site](https://example.com), [unsafe](javascript:alert).\n\nHTML stays text: <b>example</b>" });
      if (request.path === "/api/update") {
        if (request.method === "POST") {
          updateJob = { phase: "running", log: ["Downloading crew…"], result: null };
          if (UPDATE === "restart") setTimeout(() => {
            updateJob = null;
            setBackend({ phase: "connecting", location: MOCK_WSL, restart: true });
            setTimeout(() => { setBackend({ phase: "ready", location: MOCK_WSL }); emit("backend-restarted"); }, 1000);
          }, 800);
          else if (UPDATE !== "running") setTimeout(() => { updateJob = UPDATE === "success" ? { phase: "done", log: ["crew updated"], result: { problem: null } } : { phase: "failed", log: ["Download failed"], result: { problem: { error: "Download failed", hint: "Try again" } } }; emit("serve-event", '{"topic":"update"}'); }, 1000);
        }
        return reply({ build: UPDATE === "source" ? "source" : "release", current: "1.0.0", exe: UPDATE_WSL ? "/home/you/.local/bin/crew" : "C:\\Program Files\\crew\\crew.exe", updatable: UPDATE !== "source", problem: UPDATE === "source" ? { error: "built from source", hint: "" } : null, job: updateJob });
      }
      return handleHc(request) ?? handle(request);
    }
    case "get_desktop": {
      const up = (backend as { phase: string }).phase === "ready";
      return {
        location: BOOT === null && !UPDATE_WSL ? { kind: "native" } : MOCK_WSL,
        // 在 crew app 的开发版里还有真的窗口：照旧画窗口按钮。
        frame: realShell() ? "custom" : "none",
        api: up ? 5 : null,
        build: up ? { version: "mock", commit: "mock" } : null,
        appVersion: "1.0.0",
        appUpdatable: UPDATE !== "source",
        legacyCookie: null,
      };
    }
    case "update_app": {
      if (UPDATE === "source") throw { message: "this app cannot be updated", hint: "use a release build", stderr: [] };
      if (appUpdateRunning) throw { message: "an update is already running", hint: "wait for it to finish", stderr: [] };
      appUpdateRunning = true;
      await new Promise((resolve) => setTimeout(resolve, 500));
      appUpdateRunning = false;
      throw { message: "Mock update failed", hint: "Try again", stderr: [] };
    }
    case "get_backend":
      return backend;
    case "get_app_config":
      return appView();
    case "set_app_config": {
      // 同外壳：先看 ops 的结构（`ops_from_json` + `check`），再看文件能不能解析（§4.36.5）。
      const ops = checkOps(args?.ops);
      if (appError !== null || appDoc === null) {
        throw appSyntaxProblem(appError ?? { line: null, column: null, message: "the file cannot be read" });
      }
      checkTables(appDoc, ops);
      const next = applyOps(appDoc, ops);
      // 内容没变就不算写（真外壳比写回后的文本）：revision 不动，页面也不会被拉回。
      if (JSON.stringify(next) !== JSON.stringify(appDoc)) {
        appDoc = next;
        appExists = true;
        appRevision += 1;
      }
      return appView();
    }
    case "retry_start":
      connectAfter(1000);
      return null;
    case "term_open": {
      const id = nextStream++;
      const stream = { data: args.onData as MockChannel<ArrayBuffer>, event: args.onEvent as MockChannel<unknown> };
      streams.set(id, stream);
      const address = /\/api\/terminals\/([^/]+)\//u.exec(String(args.path))?.[1] ?? "?";
      later(() => {
        // 同 hc：回报的就是握手要的尺寸。
        const query = new URLSearchParams(String(args.path).split("?")[1] ?? "");
        stream.event.onmessage({ type: "size", cols: Number(query.get("cols") ?? 80), rows: Number(query.get("rows") ?? 24) });
        if (DEMO) demoAttachStream(id, address, (text) => send(stream, text));
        else if (REPLAY_LINES > 0) replay(stream, address);
        else send(stream, greeting(address));
        if (CJK_LINES > 0) setTimeout(() => floodCjk(stream, address), 200);
      });
      return id;
    }
    case "term_input": {
      const stream = streams.get(Number(args.id));
      if (stream !== undefined) later(() => send(stream, echo(args.data as number[])));
      return null;
    }
    case "term_close":
      demoDetachStream(Number(args.id));
      streams.delete(Number(args.id));
      return null;
    case "term_text":
    case "term_ack":
    case "set_ui_lang":
    case "set_ui_theme":
    case "page_ready":
      return null;
    case "list_fonts":
      // 常见的系统字体；浏览器里没装的那些，页面量宽度时会认作比例字体（终端列表里就不出现）。
      return [
        "Arial", "Cascadia Code", "Cascadia Mono", "Consolas", "Courier New", "DejaVu Sans", "DejaVu Sans Mono",
        "DejaVu Serif", "Georgia", "JetBrains Mono", "Liberation Mono", "Liberation Sans", "Microsoft YaHei",
        "Noto Sans", "Noto Sans CJK SC", "Noto Sans Mono", "Noto Serif", "Segoe UI", "Times New Roman", "Ubuntu",
      ];
    case "switch_location":
      console.info("crew mock: switch_location (the real shell would open the location picker)");
      return null;
    default:
      throw new Error(`the mock shell has no command ${command}`);
  }
}

(globalThis as { __CREW_MOCK_TAURI__?: unknown }).__CREW_MOCK_TAURI__ = {
  core: { invoke, Channel },
  event: {
    listen: async (event: string, handler: (raw: unknown) => void) => {
      const set = listeners.get(event) ?? new Set<(raw: unknown) => void>();
      set.add(handler);
      listeners.set(event, set);
      return () => set.delete(handler);
    },
  },
};
console.info("crew mock backend installed (web/dev/mock)");
