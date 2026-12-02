// 终端流经 Tauri IPC（PLAN §4.31.1）：`term_open` 给两个 Channel，`onData` 收原始字节、`onEvent` 收
// size / error / closed；键入、尺寸、流控、关闭各是一条命令。外壳到 serve 那一段是 stdio，页面看不见。
//
// 判断写成纯函数（`linkEvent`、`IpcLinkState`），`ipcLink.test.ts` 直接测；`openIpcLink` 只是接线。

import { channel, invoke } from "../../api/ipc.ts";
import { CLOSE_ABNORMAL, type LinkEvents, type OpenLink, type TermLink } from "./link.ts";

/** `onEvent` 的消息（§4.31.1 `TermEvent`）。 */
export type TermEvent =
  | { type: "size"; cols: number; rows: number }
  | { type: "error"; status: number; error: string; hint: string }
  | { type: "closed"; code: number; reason: string };

/** 一条 `TermEvent` 交给 `LinkEvents`：size = 连上了加第一条文本帧；error = 没连上（1006）；closed 原样。 */
export function deliverEvent(event: unknown, events: LinkEvents): "open" | "closed" | null {
  if (typeof event !== "object" || event === null) return null;
  const e = event as Record<string, unknown>;
  if (e.type === "size" && typeof e.cols === "number" && typeof e.rows === "number") {
    events.open();
    events.text(JSON.stringify({ cols: e.cols, rows: e.rows }));
    return "open";
  }
  if (e.type === "error") {
    events.close(CLOSE_ABNORMAL, typeof e.error === "string" ? e.error : "");
    return "closed";
  }
  if (e.type === "closed" && typeof e.code === "number") {
    events.close(e.code, typeof e.reason === "string" ? e.reason : "");
    return "closed";
  }
  return null;
}

/** `onData` 的消息：外壳发的是原始字节（`ArrayBuffer`）；旧版 Tauri 可能给数字数组。 */
export function bytesOf(message: unknown): Uint8Array | null {
  if (message instanceof ArrayBuffer) return new Uint8Array(message);
  if (ArrayBuffer.isView(message)) return new Uint8Array(message.buffer, message.byteOffset, message.byteLength);
  if (Array.isArray(message)) return Uint8Array.from(message as number[]);
  return null;
}

type Invoke = (command: string, args: Record<string, unknown>) => Promise<unknown>;

/**
 * 一条流在页面这边的状态：`term_open` 的 id 回来之前，键入、流控、关闭先排着；之后按顺序发。
 * 命令一条接一条地发（上一条的 invoke 结束才发下一条）：键入的顺序不能被 IPC 打乱。
 */
export class IpcLinkState {
  private id: number | null = null;
  private queue: [string, Record<string, unknown>][] = [];
  private sending = false;
  private pendingAck = 0;
  /** 页面关了这条流（`close()`）：之后不再发任何命令，只剩一条 term_close。 */
  closed = false;
  /** 外壳说流结束了（closed / error）：之后的事件不再交给会话。 */
  ended = false;
  connected = false;

  private readonly call: Invoke;

  constructor(call: Invoke) {
    this.call = call;
  }

  /** `term_open` 回来了。 */
  opened(id: number): void {
    this.id = id;
    if (this.pendingAck > 0) {
      this.queue.unshift(["term_ack", { bytes: this.pendingAck }]);
      this.pendingAck = 0;
    }
    if (this.closed) this.queue = [["term_close", {}]];
    this.pump();
  }

  send(command: string, args: Record<string, unknown>): void {
    if (this.closed) return;
    this.queue.push([command, args]);
    this.pump();
  }

  ack(bytes: number): void {
    if (this.closed || bytes <= 0) return;
    if (this.id === null) {
      this.pendingAck += bytes;
      return;
    }
    this.send("term_ack", { bytes });
  }

  close(): void {
    if (this.closed) return;
    this.closed = true;
    this.connected = false;
    // 还没拿到 id：等 `opened` 再关（那时只发一条 term_close）。
    this.queue = this.id === null ? [] : [["term_close", {}]];
    this.pump();
  }

  private pump(): void {
    if (this.sending || this.id === null) return;
    const next = this.queue.shift();
    if (next === undefined) return;
    this.sending = true;
    const [command, args] = next;
    this.call(command, { ...args, id: this.id })
      .catch((err: unknown) => console.warn(`crew: ${command} failed`, err))
      .finally(() => {
        this.sending = false;
        this.pump();
      });
  }
}

export const openIpcLink: OpenLink = (path, events) => {
  const state = new IpcLinkState(invoke);
  const forward: LinkEvents = {
    open: () => {
      if (state.closed || state.ended) return;
      state.connected = true;
      events.open();
    },
    text: (text) => {
      if (!state.closed && !state.ended) events.text(text);
    },
    data: (bytes) => {
      if (!state.closed && !state.ended) events.data(bytes);
    },
    close: (code, reason) => {
      if (state.closed || state.ended) return;
      state.ended = true;
      state.connected = false;
      events.close(code, reason);
    },
  };
  const onData = channel<unknown>((message) => {
    const bytes = bytesOf(message);
    if (bytes !== null) forward.data(bytes);
  });
  const onEvent = channel<unknown>((message) => void deliverEvent(message, forward));
  invoke("term_open", { path, onData, onEvent }).then(
    (id) => {
      if (typeof id === "number") state.opened(id);
      else forward.close(CLOSE_ABNORMAL, "term_open returned no id");
    },
    // 回调在微任务里，不会早于 `openIpcLink` 返回（`link.ts` 的约定）。
    (err: unknown) => forward.close(CLOSE_ABNORMAL, err instanceof Error ? err.message : String(err)),
  );
  const link: TermLink = {
    get open() {
      return state.connected && !state.closed && !state.ended;
    },
    sendBinary: (frame) => state.send("term_input", { data: Array.from(frame) }),
    sendText: (text) => state.send("term_text", { text }),
    ack: (bytes) => state.ack(bytes),
    close: () => state.close(),
  };
  return link;
};
