// 「这次交互是键盘还是指针、按下时焦点在不在左栏行上」（复审 2-2 / 2-4）：决定换内容后焦点进内容
// 还是留在左栏那一行。只测纯状态：`useKeyDispatch` 在 window 捕获阶段吞掉应用快捷键，别处的
// keydown 监听收不到，所以键盘这一侧必须由它记（`noteKeyInput`）。

import assert from "node:assert/strict";
import { test } from "node:test";

import { inputIntentNow, noteKeyInput, notePointerInput, takeInputIntent } from "./inputModality.ts";

test("a swallowed shortcut still counts as keyboard input", () => {
  notePointerInput(true);
  // `Ctrl+Tab` 这类应用快捷键在 `useKeyDispatch` 的捕获处理里就 `stopPropagation` 了，事件到不了
  // 挂在 document 上的监听；只要它经过 `noteKeyInput`，这一次就还是键盘交互。
  noteKeyInput(true);
  assert.deepEqual(inputIntentNow(), { pointer: false, inRow: true });
  assert.deepEqual(takeInputIntent(), { pointer: false, inRow: true });
});

test("taking the intent clears it so an automatic change is not called a pointer one", () => {
  notePointerInput(false);
  assert.deepEqual(takeInputIntent(), { pointer: true, inRow: false });
  assert.deepEqual(takeInputIntent(), { pointer: false, inRow: false });
  assert.deepEqual(inputIntentNow(), { pointer: false, inRow: false });
});

test("the intent remembers whether focus was on a row when the user acted", () => {
  // 换完内容之后再看 `document.activeElement` 已经晚了：新挂载的终端格会先抢焦点。
  notePointerInput(true);
  assert.deepEqual(inputIntentNow(), { pointer: true, inRow: true });
  noteKeyInput(false);
  assert.deepEqual(inputIntentNow(), { pointer: false, inRow: false });
});

test("a later pointer press wins over an earlier key press", () => {
  noteKeyInput(true);
  notePointerInput(false);
  assert.deepEqual(takeInputIntent(), { pointer: true, inRow: false });
});
