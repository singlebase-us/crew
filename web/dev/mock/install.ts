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
// - `mockBoot=<毫秒>`：像外壳冷启动 WSL 那样，开窗后这么久 serve 才连上，期间页面画骨架屏（PLAN §4.12「启动」）；
//   `mockBoot=hold` 一直连不上（截骨架屏用），`mockBoot=fail` 直接失败（截失败屏用，「重试」后 1 秒连上）。

import type { WireRequest } from "../../src/api/wire.ts";
import { handle } from "./backend.ts";
import { greeting } from "./data.ts";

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
const REPLAY_LINES = knob("mockReplay", 0);
const CHUNK_MS = knob("mockChunkMs", 4);
const BOOT = knobs.get("mockBoot");

/** 假外壳的连接状态（`get_backend`）与订阅者（`backend-state`）。 */
const MOCK_WSL = { kind: "wsl", distro: "Ubuntu" };
let backend: unknown =
  BOOT === null ? { phase: "ready", location: { kind: "native" } } : { phase: "connecting", location: MOCK_WSL, restart: false };
const listeners = new Map<string, Set<() => void>>();
function emit(event: string): void {
  for (const handler of listeners.get(event) ?? []) handler();
}
function setBackend(next: unknown): void {
  backend = next;
  emit("backend-state");
}
const MOCK_FAILURE = {
  phase: "failed",
  location: MOCK_WSL,
  problem: {
    message: "crew serve said hello with api 4, but this app needs api 5",
    hint: "update crew in the distribution (for example run make install-linux there), then press Retry",
    stderr: ["crew-desktop: starting WSL (Ubuntu)", "crew-desktop: using /home/you/.cargo/bin/crew (Found)"],
    open_advanced: false,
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
    case "api":
      if (API_DELAY_MS > 0) await new Promise((resolve) => setTimeout(resolve, API_DELAY_MS));
      return handle(args as unknown as WireRequest);
    case "get_desktop": {
      const up = (backend as { phase: string }).phase === "ready";
      return {
        location: BOOT === null ? { kind: "native" } : MOCK_WSL,
        // 在 crew app 的开发版里还有真的窗口：照旧画窗口按钮。
        frame: realShell() ? "custom" : "none",
        api: up ? 5 : null,
        build: up ? { version: "mock", commit: "mock" } : null,
        legacyCookie: null,
      };
    }
    case "get_backend":
      return backend;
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
        if (REPLAY_LINES > 0) replay(stream, address);
        else send(stream, greeting(address));
      });
      return id;
    }
    case "term_input": {
      const stream = streams.get(Number(args.id));
      if (stream !== undefined) later(() => send(stream, echo(args.data as number[])));
      return null;
    }
    case "term_close":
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
    listen: async (event: string, handler: () => void) => {
      const set = listeners.get(event) ?? new Set<() => void>();
      set.add(handler);
      listeners.set(event, set);
      return () => set.delete(handler);
    },
  },
};
console.info("crew mock backend installed (web/dev/mock)");
