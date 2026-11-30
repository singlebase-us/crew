// Shift+Enter 等带修饰的回车：和 hc 自己的按键编码一致（`hc keys` 实测值，见 keyboard.ts 头注释），
// 并跟着终端里程序的键盘模式变。

import assert from "node:assert/strict";
import { test } from "node:test";
import { csiParam, type EnterKey, KeyboardMode, modifiedEnter } from "./keyboard.ts";

const key = (mods: Partial<EnterKey> = {}): EnterKey => ({
  key: "Enter",
  shiftKey: false,
  altKey: false,
  ctrlKey: false,
  metaKey: false,
  ...mods,
});
const legacy = { flags: 0, otherKeys: 0 };
const kitty = { flags: 1, otherKeys: 0 };

test("modified Enter uses CSI u while the program has the kitty keyboard protocol on", () => {
  assert.equal(modifiedEnter(key({ shiftKey: true }), kitty), "\x1b[13;2u");
  assert.equal(modifiedEnter(key({ altKey: true }), kitty), "\x1b[13;3u");
  assert.equal(modifiedEnter(key({ shiftKey: true, altKey: true }), kitty), "\x1b[13;4u");
  assert.equal(modifiedEnter(key({ ctrlKey: true }), kitty), "\x1b[13;5u");
  assert.equal(modifiedEnter(key({ ctrlKey: true, shiftKey: true }), kitty), "\x1b[13;6u");
  assert.equal(modifiedEnter(key({ ctrlKey: true, altKey: true }), kitty), "\x1b[13;7u");
  // 任何标志位都算开了协议（hc 对 flags 31 也是这个写法）。
  assert.equal(modifiedEnter(key({ shiftKey: true }), { flags: 31, otherKeys: 0 }), "\x1b[13;2u");
});

test("modified Enter falls back to the modifyOtherKeys form without the kitty protocol", () => {
  assert.equal(modifiedEnter(key({ shiftKey: true }), legacy), "\x1b[27;2;13~");
  assert.equal(modifiedEnter(key({ altKey: true }), legacy), "\x1b\r");
  assert.equal(modifiedEnter(key({ shiftKey: true, altKey: true }), legacy), "\x1b[27;4;13~");
  assert.equal(modifiedEnter(key({ ctrlKey: true }), legacy), "\x1b[27;5;13~");
  assert.equal(modifiedEnter(key({ ctrlKey: true, shiftKey: true }), legacy), "\x1b[27;6;13~");
  assert.equal(modifiedEnter(key({ ctrlKey: true, altKey: true }), legacy), "\x1b[27;7;13~");
  // 程序开了 modifyOtherKeys 时 Alt+Enter 也不再是 ESC CR。
  assert.equal(modifiedEnter(key({ altKey: true }), { flags: 0, otherKeys: 2 }), "\x1b[27;3;13~");
});

test("plain Enter, Cmd or Win with Enter, composition and other keys stay with xterm", () => {
  assert.equal(modifiedEnter(key(), kitty), null);
  assert.equal(modifiedEnter(key(), legacy), null);
  assert.equal(modifiedEnter(key({ shiftKey: true, metaKey: true }), kitty), null);
  assert.equal(modifiedEnter(key({ shiftKey: true, isComposing: true }), kitty), null);
  assert.equal(modifiedEnter(key({ key: "a", shiftKey: true }), kitty), null);
  assert.equal(modifiedEnter(key({ key: "Tab", shiftKey: true }), legacy), null);
});

test("KeyboardMode follows set, push, pop and reset like the kitty protocol stack", () => {
  const mode = new KeyboardMode();
  assert.equal(mode.flags, 0);
  mode.set(1, 1); // hc 在 attach 时给的当前值：CSI = 1 ; 1 u
  assert.equal(mode.flags, 1);
  mode.set(4, 2);
  assert.equal(mode.flags, 5);
  mode.set(1, 3);
  assert.equal(mode.flags, 4);
  mode.push(31);
  assert.equal(mode.flags, 31);
  mode.push(1);
  mode.pop(1);
  assert.equal(mode.flags, 31);
  mode.pop(1);
  assert.equal(mode.flags, 4);
  mode.pop(5); // 弹空了回到 0，不出错
  assert.equal(mode.flags, 0);
  mode.push(1);
  mode.otherKeys = 2;
  mode.reset();
  assert.deepEqual([mode.flags, mode.otherKeys], [0, 0]);
  mode.pop(1);
  assert.equal(mode.flags, 0);
});

test("KeyboardMode keeps a bounded stack and drops the oldest level", () => {
  const mode = new KeyboardMode();
  for (let i = 1; i <= 40; i += 1) mode.push(i);
  for (let i = 0; i < 16; i += 1) mode.pop(1);
  assert.equal(mode.flags, 24, "最老的 24 层被丢掉，弹完 16 层停在第 24 次 push 之前的值");
  mode.pop(1);
  assert.equal(mode.flags, 0);
});

test("csiParam reads plain numbers and falls back for missing or sub-parameters", () => {
  assert.equal(csiParam([1, 2], 0, 0), 1);
  assert.equal(csiParam([1, 2], 1, 1), 2);
  assert.equal(csiParam([1], 1, 1), 1);
  assert.equal(csiParam([], 0, 1), 1);
  assert.equal(csiParam([[3, 4]], 0, 7), 7);
  assert.equal(csiParam([0], 0, 1), 1);
});
