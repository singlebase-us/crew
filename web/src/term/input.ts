// 终端页的键入（PLAN §4.23）：把 xterm 交来的按键编码成 WS 二进制帧。
// 单独一个纯函数模块：`web-test` 用 node 跑，不碰 DOM。

/**
 * Ctrl+\：`hc attach` 在客户端拦下当「离开」键，终端里的程序平时收不到；转发过去会变成 SIGQUIT。
 * 网页里不发（服务端也会挡）。
 */
export const DETACH_KEY = 0x1c;

/** 服务端每帧客户端帧的上限（`src/serve/ws.rs` 的 `MAX_CLIENT_PAYLOAD`），超了会断开连接。 */
export const MAX_FRAME_BYTES = 1024;

/**
 * xterm 交来的按键（`onData` 的字符串）→ 要发的二进制帧：UTF-8 编码、去掉 Ctrl+\、
 * 按 `MAX_FRAME_BYTES` 切开。切在多字节字符中间也没关系：服务端按顺序把字节接起来交给终端。
 */
export function inputFrames(data: string): Uint8Array<ArrayBuffer>[] {
  return chunk(new TextEncoder().encode(data).filter((byte) => byte !== DETACH_KEY));
}

/**
 * `onBinary` 交来的字符串（每个字符是一个 0–255 的字节，鼠标上报等用它）→ 二进制帧，
 * 不做 UTF-8 编码。
 */
export function binaryFrames(data: string): Uint8Array<ArrayBuffer>[] {
  const bytes = Uint8Array.from(data, (ch) => ch.charCodeAt(0) & 0xff);
  return chunk(bytes.filter((byte) => byte !== DETACH_KEY));
}

function chunk(bytes: Uint8Array<ArrayBuffer>): Uint8Array<ArrayBuffer>[] {
  const out: Uint8Array<ArrayBuffer>[] = [];
  for (let at = 0; at < bytes.length; at += MAX_FRAME_BYTES) {
    out.push(bytes.subarray(at, at + MAX_FRAME_BYTES));
  }
  return out;
}
