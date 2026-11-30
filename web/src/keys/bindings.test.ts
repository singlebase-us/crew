// 按键 → 命令：缩放热键只认那几个组合、终端聚焦时 Ctrl+S 不拦、应用快捷键在输入框和弹层里让路。

import assert from "node:assert/strict";
import { test } from "node:test";
import {
  bubbleCommands,
  captureCommand,
  type KeyContext,
  type KeyLike,
  prevents,
  wheelZoom,
  wheelZooms,
  zoomAction,
} from "./bindings.ts";

function key(over: Partial<KeyLike>): KeyLike {
  return { key: "", code: "", ctrlKey: false, metaKey: false, altKey: false, shiftKey: false, defaultPrevented: false, ...over };
}

test("zoomAction knows Ctrl (Cmd on macOS) with = + - 0 and the keypad", () => {
  assert.equal(zoomAction(key({ ctrlKey: true, key: "=", code: "Equal" }), false), "in");
  assert.equal(zoomAction(key({ ctrlKey: true, key: "+", code: "Equal" }), false), "in");
  assert.equal(zoomAction(key({ ctrlKey: true, key: "+", code: "NumpadAdd" }), false), "in");
  assert.equal(zoomAction(key({ ctrlKey: true, key: "-", code: "Minus" }), false), "out");
  assert.equal(zoomAction(key({ ctrlKey: true, key: "-", code: "NumpadSubtract" }), false), "out");
  assert.equal(zoomAction(key({ ctrlKey: true, key: "0", code: "Digit0" }), false), "reset");
  assert.equal(zoomAction(key({ metaKey: true, key: "=", code: "Equal" }), true), "in");
});

test("zoomAction ignores everything else", () => {
  for (const [event, mac] of [
    [key({ key: "=", code: "Equal" }), false],
    [key({ ctrlKey: true, altKey: true, key: "=", code: "Equal" }), false],
    [key({ metaKey: true, key: "=", code: "Equal" }), false],
    [key({ ctrlKey: true, key: "=", code: "Equal" }), true],
    [key({ ctrlKey: true, key: "c", code: "KeyC" }), false],
    [key({ ctrlKey: true, key: "1", code: "Digit1" }), false],
  ] as const) {
    assert.equal(zoomAction(event, mac), null, JSON.stringify(event));
  }
});

test("wheelZoom makes one step per notch and carries trackpad remainders", () => {
  assert.deepEqual(wheelZoom(0, -100, 0), { carry: 0, steps: 1 });
  assert.deepEqual(wheelZoom(0, 100, 0), { carry: 0, steps: -1 });
  assert.deepEqual(wheelZoom(0, -30, 0), { carry: 30, steps: 0 });
  assert.deepEqual(wheelZoom(90, -30, 0), { carry: 20, steps: 1 });
  assert.deepEqual(wheelZoom(0, -3, 1), { carry: 20, steps: 1 });
  assert.deepEqual(wheelZoom(50, 5, 2), { carry: 0, steps: -1 });
});

const ctx = (over: Partial<KeyContext> = {}): KeyContext => ({
  mac: false,
  dialogOpen: false,
  target: "other",
  zoomActive: true,
  paneActive: true,
  ...over,
});

test("zoom is captured only while a terminal is shown", () => {
  const event = key({ ctrlKey: true, key: "=", code: "Equal" });
  assert.deepEqual(captureCommand(event, ctx()), { kind: "zoom", action: "in" });
  assert.equal(captureCommand(event, ctx({ zoomActive: false })), null);
  // 焦点在终端（它的文本框）里也拦：缩放键不发给程序。
  assert.deepEqual(captureCommand(event, ctx({ target: "field" })), { kind: "zoom", action: "in" });
  assert.equal(captureCommand(key({ ctrlKey: true, key: "s", code: "KeyS" }), ctx()), null);
});

test("Ctrl+S is never captured, so it still reaches a focused terminal's program", () => {
  const save = key({ ctrlKey: true, key: "s", code: "KeyS" });
  assert.equal(captureCommand(save, ctx({ target: "field" })), null);
  assert.deepEqual(bubbleCommands(save, ctx({ target: "field" })), [{ kind: "save" }]);
  // 编辑器自己存过（defaultPrevented）就不再存一遍；弹层开着时不存。
  assert.deepEqual(bubbleCommands({ ...save, defaultPrevented: true }, ctx()), []);
  assert.deepEqual(bubbleCommands(save, ctx({ dialogOpen: true })), []);
  assert.deepEqual(bubbleCommands(key({ metaKey: true, key: "S", code: "KeyS" }), ctx()), [{ kind: "save" }]);
});

test("app shortcuts stay out of inputs, editors and the terminal", () => {
  for (const [k, command] of [
    ["/", { kind: "focus-search" }],
    ["?", { kind: "help" }],
    ["j", { kind: "staff-step", step: 1 }],
    ["k", { kind: "staff-step", step: -1 }],
  ] as const) {
    assert.deepEqual(bubbleCommands(key({ key: k }), ctx()), [command], k);
    for (const target of ["field", "editable", "search"] as const) {
      assert.deepEqual(bubbleCommands(key({ key: k }), ctx({ target })), [], `${k} in ${target}`);
    }
    assert.deepEqual(bubbleCommands(key({ key: k }), ctx({ dialogOpen: true })), [], `${k} with a dialog`);
    assert.deepEqual(bubbleCommands(key({ key: k, ctrlKey: true }), ctx()), [], `Ctrl+${k}`);
    assert.deepEqual(bubbleCommands(key({ key: k, altKey: true }), ctx()), [], `Alt+${k}`);
  }
});

test("Esc and Enter in the search box, and Esc for the current content", () => {
  assert.deepEqual(bubbleCommands(key({ key: "Escape" }), ctx({ target: "search" })), [
    { kind: "escape" },
    { kind: "search-escape" },
  ]);
  assert.deepEqual(bubbleCommands(key({ key: "Enter" }), ctx({ target: "search" })), [{ kind: "search-enter" }]);
  assert.deepEqual(bubbleCommands(key({ key: "Enter" }), ctx()), []);
  assert.deepEqual(bubbleCommands(key({ key: "Escape" }), ctx({ dialogOpen: true })), [{ kind: "escape" }]);
  assert.deepEqual(bubbleCommands(key({ key: "Escape", defaultPrevented: true }), ctx()), []);
});

test("only save, focus-search and zoom swallow the key", () => {
  assert.equal(prevents({ kind: "save" }), true);
  assert.equal(prevents({ kind: "focus-search" }), true);
  assert.equal(prevents({ kind: "zoom", action: "out" }), true);
  assert.equal(prevents({ kind: "help" }), false);
  assert.equal(prevents({ kind: "escape" }), false);
  assert.equal(prevents({ kind: "staff-step", step: 1 }), false);
});

test("wheel zoom needs Ctrl, or Cmd on macOS", () => {
  assert.equal(wheelZooms({ ctrlKey: true, metaKey: false }, false), true);
  assert.equal(wheelZooms({ ctrlKey: false, metaKey: true }, false), false);
  assert.equal(wheelZooms({ ctrlKey: false, metaKey: true }, true), true);
  assert.equal(wheelZooms({ ctrlKey: false, metaKey: false }, true), false);
});

test("Ctrl+Shift+W closes the focused pane, Ctrl+W still reaches the program", () => {
  const close = key({ ctrlKey: true, shiftKey: true, key: "W", code: "KeyW" });
  assert.deepEqual(captureCommand(close, ctx()), { kind: "close-pane" });
  assert.deepEqual(captureCommand(close, ctx({ target: "field" })), { kind: "close-pane" });
  assert.deepEqual(captureCommand(key({ metaKey: true, shiftKey: true, key: "w", code: "KeyW" }), ctx({ mac: true })), { kind: "close-pane" });
  assert.equal(captureCommand(key({ ctrlKey: true, key: "w", code: "KeyW" }), ctx()), null);
  // 没有聚焦的格子时留给浏览器。
  assert.equal(captureCommand(close, ctx({ paneActive: false })), null);
  assert.equal(prevents({ kind: "close-pane" }), true);
});
