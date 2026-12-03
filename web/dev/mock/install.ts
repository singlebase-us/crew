// mock 模式的入口（开发专用）：`CREW_MOCK=1 pnpm dev` 时由 web/vite.config.ts 的 `crewMock` 插件注入 app.html，
// 在页面脚本之前运行。它装一份假的外壳 `globalThis.__CREW_MOCK_TAURI__`（形状同 `web/src/api/ipc.ts` 里的
// `TauriGlobal`），`ipc.ts` 只在开发构建（`__CREW_DEV__`）里认它：`/api/*` 交给 `backend.ts`，终端回显键入。
//
// 浏览器里直接打开、或在 crew app 的开发版里（窗口按钮仍走真外壳）都能用；正式构建里没有这些代码。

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
      return handle(args as unknown as WireRequest);
    case "get_desktop":
      return {
        location: { kind: "native" },
        // 在 crew app 的开发版里还有真的窗口：照旧画窗口按钮。
        frame: realShell() ? "custom" : "none",
        api: 3,
        build: { version: "mock", commit: "mock" },
        legacyCookie: null,
      };
    case "term_open": {
      const id = nextStream++;
      const stream = { data: args.onData as MockChannel<ArrayBuffer>, event: args.onEvent as MockChannel<unknown> };
      streams.set(id, stream);
      const address = /\/api\/terminals\/([^/]+)\//u.exec(String(args.path))?.[1] ?? "?";
      later(() => {
        stream.event.onmessage({ type: "size", cols: 80, rows: 24 });
        send(stream, greeting(address));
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
  event: { listen: async () => () => {} },
};
console.info("crew mock backend installed (web/dev/mock)");
