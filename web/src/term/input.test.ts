// 键入的纯函数：按键不能丢字节、不能把 Ctrl+\ 发出去、不能发超过服务端上限的帧。

import assert from "node:assert/strict";
import { test } from "node:test";
import { binaryFrames, inputFrames, MAX_FRAME_BYTES } from "./input.ts";

test("inputFrames encodes UTF-8 and drops only Ctrl+backslash", () => {
  assert.deepEqual(inputFrames("ls 中\x1c\r\x1b[A\x03"), [
    Uint8Array.from([0x6c, 0x73, 0x20, 0xe4, 0xb8, 0xad, 0x0d, 0x1b, 0x5b, 0x41, 0x03]),
  ]);
  assert.deepEqual(inputFrames("\x1c"), []);
  assert.deepEqual(inputFrames(""), []);
});

test("inputFrames splits a long paste at the frame limit without losing bytes", () => {
  const text = "中".repeat(700); // 2100 字节
  const frames = inputFrames(text);
  assert.deepEqual(
    frames.map((f) => f.length),
    [MAX_FRAME_BYTES, MAX_FRAME_BYTES, 2100 - 2 * MAX_FRAME_BYTES],
  );
  const joined = new Uint8Array(frames.reduce((n, f) => n + f.length, 0));
  frames.reduce((at, f) => (joined.set(f, at), at + f.length), 0);
  assert.equal(new TextDecoder().decode(joined), text);
});

test("binaryFrames keeps each character as one byte", () => {
  assert.deepEqual(binaryFrames("\x1b[M \xff!\x1c"), [Uint8Array.from([0x1b, 0x5b, 0x4d, 0x20, 0xff, 0x21])]);
});
