// 一条终端流的传输（PLAN §4.31）：会话服务（`TermSessions.ts`）只认这个接口，实现是 Tauri IPC 的
// Channel（`ipcLink.ts`），由 main.tsx 装上。消息的含义沿用 WebSocket 时代（§4.26 V2-be）：
//
// - 服务端 → 页面：第一条文本是 hc 实际给的尺寸 `{"cols","rows"}`，之后是原始终端字节；
// - 页面 → 服务端：键入的字节（二进制），尺寸 / 配色（文本 JSON）；
// - 结束：关闭码 1000 正常、4000 终端已结束（reason 是 `{"exit_code":…}`）、1012 serve 重启或退出，
//   没连上（打开失败）用 1006，和 WebSocket 握手失败时一样。

export interface LinkEvents {
  /** 连上了。 */
  open(): void;
  /** 服务端的文本消息。 */
  text(text: string): void;
  /** 一段终端输出。 */
  data(bytes: Uint8Array): void;
  /** 结束（含没连上）。之后不再有事件。 */
  close(code: number, reason: string): void;
}

export interface TermLink {
  /** 已经连上、还没结束：这时才发得出去。 */
  readonly open: boolean;
  sendBinary(frame: Uint8Array<ArrayBuffer>): void;
  sendText(text: string): void;
  /**
   * 流控（§4.31.1 `term_ack`）：`data` 交来的字节写进 xterm 之后报告字节数，背压从这里一路传到 hc。
   */
  ack(bytes: number): void;
  close(): void;
}

/**
 * 打开一条流。`path` 是 `streamPath()` 拼出来的地址。实现保证：`events` 的回调都不在 `openLink` 返回之前
 * 被调用（调用方可以在返回之后再把返回值存进自己的状态）。
 */
export type OpenLink = (path: string, events: LinkEvents) => TermLink;

/** 没连上时的关闭码（同 WebSocket 的 1006）。 */
export const CLOSE_ABNORMAL = 1006;

/** 占位：还没打开、或已经结束的流。什么都发不出去。 */
export const CLOSED_LINK: TermLink = {
  open: false,
  sendBinary: () => {},
  sendText: () => {},
  ack: () => {},
  close: () => {},
};

/** 没有传输（不在 app 里）：流立刻以「没连上」结束。 */
const unavailable: OpenLink = (_path, events) => {
  queueMicrotask(() => events.close(CLOSE_ABNORMAL, "not running inside the crew app"));
  return CLOSED_LINK;
};

let current: OpenLink = unavailable;

/** 装上传输（main.tsx 在 app 里装 `openIpcLink`）。 */
export function setOpenLink(next: OpenLink): void {
  current = next;
}

export const openLink: OpenLink = (path, events) => current(path, events);
