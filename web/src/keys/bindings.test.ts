// 按键 → 命令：缩放热键只认那几个组合、终端聚焦时 Ctrl+S 不拦、应用快捷键在输入框和弹层里让路。

import assert from "node:assert/strict";
import { test } from "node:test";
import {
  bubbleCommands,
  captureAction,
  captureCommand,
  type KeyContext,
  type KeyLike,
  prevents,
  tabStripScroll,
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

test("tabStripScroll turns both deltaY and deltaX into horizontal scrolling", () => {
  // 用户 2026-12-02：标签多了，鼠标竖着滚与触控板横着滑都让标签栏左右滚（VS Code 的标签栏同样）。
  const plain = (deltaX: number, deltaY: number, extra: Partial<{ ctrlKey: boolean; metaKey: boolean; deltaMode: number }> = {}) => ({
    ctrlKey: false,
    metaKey: false,
    deltaMode: 0,
    deltaX,
    deltaY,
    ...extra,
  });
  assert.equal(tabStripScroll(plain(0, 100), false), 100);
  assert.equal(tabStripScroll(plain(0, -100), false), -100);
  // 触控板横着滑：deltaX 优先，哪怕 deltaY 也有一点噪声。
  assert.equal(tabStripScroll(plain(37, 3), false), 37);
  // 按行（Firefox 式 deltaMode 1）折成像素；按页（2）当三格。
  assert.equal(tabStripScroll(plain(0, 3, { deltaMode: 1 }), false), 120);
  assert.equal(tabStripScroll(plain(0, 1, { deltaMode: 2 }), false), 300);
  // 没动 / 不是有限数：不接。
  assert.equal(tabStripScroll(plain(0, 0), false), 0);
  assert.equal(tabStripScroll(plain(0, Number.NaN), false), 0);
  // Ctrl+滚轮（含 macOS 的 ⌘）是缩放，不抢。
  assert.equal(tabStripScroll(plain(0, 100, { ctrlKey: true }), false), 0);
  assert.equal(tabStripScroll(plain(0, 100, { metaKey: true }), true), 0);
  assert.equal(tabStripScroll(plain(0, 100, { metaKey: true }), false), 100);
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
  inStaffList: false,
  zoomActive: true,
  paneActive: true,
  ...over,
});

test("zoom keys size the terminal font while a terminal is shown and the whole window elsewhere", () => {
  const event = key({ ctrlKey: true, key: "=", code: "Equal" });
  assert.deepEqual(captureCommand(event, ctx()), { kind: "zoom", action: "in" });
  assert.deepEqual(captureCommand(event, ctx({ zoomActive: false })), { kind: "ui-zoom", action: "in" });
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
  // 搜索框之外的 Enter 是「打开高亮着的员工」（O3），控件上的 Enter 归控件自己。
  assert.deepEqual(bubbleCommands(key({ key: "Enter" }), ctx({ target: "control" })), []);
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
  // 没有聚焦的格子时留给浏览器；弹层开着时让给弹层（和 Ctrl+Tab 一样，不该关掉弹层下面的格子）。
  assert.equal(captureCommand(close, ctx({ paneActive: false })), null);
  assert.equal(captureCommand(close, ctx({ dialogOpen: true })), null);
  assert.equal(prevents({ kind: "close-pane" }), true);
});

test("Ctrl+Tab and Ctrl+Shift+Tab cycle tabs, and Ctrl+Tab still reaches the program", () => {
  assert.deepEqual(captureCommand(key({ ctrlKey: true, key: "Tab", code: "Tab" }), ctx()), { kind: "cycle-tab", step: 1 });
  assert.deepEqual(
    captureCommand(key({ ctrlKey: true, shiftKey: true, key: "Tab", code: "Tab" }), ctx()),
    { kind: "cycle-tab", step: -1 },
  );
  // 终端聚焦时也拦（传统编码里 Ctrl+Tab 与 Tab 没有区别，程序收不到）。
  assert.deepEqual(captureCommand(key({ ctrlKey: true, key: "Tab", code: "Tab" }), ctx({ target: "field" })), {
    kind: "cycle-tab",
    step: 1,
  });
  // 没有聚焦的格子、弹层开着时都让出去。
  assert.equal(captureCommand(key({ ctrlKey: true, key: "Tab", code: "Tab" }), ctx({ paneActive: false })), null);
  assert.equal(captureCommand(key({ ctrlKey: true, key: "Tab", code: "Tab" }), ctx({ dialogOpen: true })), null);
  // 单按 Tab（没有修饰键）是终端里的补全，不拦。
  assert.equal(captureCommand(key({ key: "Tab", code: "Tab" }), ctx()), null);
});

test("Ctrl+Tab is Ctrl on macOS too, because Cmd+Tab belongs to the system", () => {
  const mac = { mac: true };
  assert.deepEqual(captureCommand(key({ ctrlKey: true, key: "Tab", code: "Tab" }), ctx(mac)), { kind: "cycle-tab", step: 1 });
  assert.deepEqual(captureCommand(key({ ctrlKey: true, shiftKey: true, key: "Tab", code: "Tab" }), ctx(mac)), {
    kind: "cycle-tab",
    step: -1,
  });
  // Cmd+Tab 被系统的应用切换器拿走，网页收不到；万一收到也不当成切标签页。
  assert.equal(captureCommand(key({ metaKey: true, key: "Tab", code: "Tab" }), ctx(mac)), null);
  // 新建标签页在 macOS 上仍是 Cmd+Shift+T（§4.26 快捷键表）。
  assert.deepEqual(captureCommand(key({ metaKey: true, shiftKey: true, key: "T", code: "KeyT" }), ctx(mac)), {
    kind: "new-tab",
  });
  assert.equal(captureCommand(key({ ctrlKey: true, shiftKey: true, key: "T", code: "KeyT" }), ctx(mac)), null);
});

test("Ctrl+Shift+T asks for a new tab, Ctrl+T reaches the program", () => {
  assert.deepEqual(captureCommand(key({ ctrlKey: true, shiftKey: true, key: "T", code: "KeyT" }), ctx()), {
    kind: "new-tab",
  });
  assert.deepEqual(captureCommand(key({ metaKey: true, shiftKey: true, key: "t", code: "KeyT" }), ctx({ mac: true })), {
    kind: "new-tab",
  });
  // 传统编码里 Ctrl+Shift+T 与 Ctrl+T 是同一个字节：不按 Shift 就不拦，发给程序。
  assert.equal(captureCommand(key({ ctrlKey: true, key: "t", code: "KeyT" }), ctx()), null);
  // 新建标签页不看有没有聚焦的格子：工作区空着时按它也不该让浏览器「重新打开刚关的标签页」，弹层除外。
  assert.deepEqual(captureCommand(key({ ctrlKey: true, shiftKey: true, key: "T", code: "KeyT" }), ctx({ paneActive: false })), {
    kind: "new-tab",
  });
  assert.equal(captureCommand(key({ ctrlKey: true, shiftKey: true, key: "T", code: "KeyT" }), ctx({ dialogOpen: true })), null);
  assert.equal(prevents({ kind: "new-tab" }), true);
  assert.equal(prevents({ kind: "cycle-tab", step: 1 }), true);
});

test("一条捕获阶段的命令照样吞掉，就算执行方说自己没处理", () => {
  // 评审 I2：只有一个标签页时 Ctrl+Tab 没有可切的标签页，`run` 会返回 false；键照样要吞，否则
  // `Tab` 作为 0x09 发给 shell 触发补全。吞不吞跟着「是不是应用占用的键」，不跟着执行结果。
  const ran: unknown[] = [];
  const ignored = (command: unknown) => {
    ran.push(command);
    return false;
  };
  assert.equal(captureAction({ kind: "cycle-tab", step: 1 }, ignored), true);
  assert.equal(captureAction({ kind: "new-tab" }, ignored), true);
  assert.deepEqual(ran, [{ kind: "cycle-tab", step: 1 }, { kind: "new-tab" }]);
  // 不是应用占用的键（`captureCommand` 返回 null）不拦：Ctrl+T、裸 Tab 照常发给程序。
  assert.equal(captureAction(null, ignored), false);
  assert.equal(ran.length, 2);
});

test("j and k move the highlight and Enter opens it", () => {
  // 交互模型 v2 O3：j / k 只移高亮，Enter 才打开（v1 的 j / k 每按一下就换员工页）。
  assert.deepEqual(bubbleCommands(key({ key: "j" }), ctx()), [{ kind: "staff-step", step: 1 }]);
  assert.deepEqual(bubbleCommands(key({ key: "k" }), ctx({ target: "control" })), [{ kind: "staff-step", step: -1 }]);
  assert.deepEqual(bubbleCommands(key({ key: "Enter" }), ctx({ inStaffList: true })), [{ kind: "staff-open" }]);
  // 按钮、链接上的 Enter 是点它自己；输入框、编辑器、终端、弹层里都不算。
  for (const target of ["control", "field", "editable"] as const) {
    assert.deepEqual(bubbleCommands(key({ key: "Enter" }), ctx({ target })), [], target);
  }
  assert.deepEqual(bubbleCommands(key({ key: "Enter" }), ctx({ dialogOpen: true })), []);
  assert.deepEqual(bubbleCommands(key({ key: "Enter", ctrlKey: true }), ctx()), []);
  assert.equal(prevents({ kind: "staff-open" }), true);
});

test("Enter opens a staff member only from the staff list, not from blank space elsewhere", () => {
  // V1 评审 U2：在协作图空白处点一下（焦点落到 BODY）再按 Enter，不能打开一个很久以前高亮过的员工。
  assert.deepEqual(bubbleCommands(key({ key: "Enter" }), ctx({ inStaffList: false })), []);
  assert.deepEqual(bubbleCommands(key({ key: "Enter" }), ctx({ inStaffList: true })), [{ kind: "staff-open" }]);
  // 左栏里的按钮（折叠箭头之类）上的 Enter 归按钮自己。
  assert.deepEqual(bubbleCommands(key({ key: "Enter" }), ctx({ inStaffList: true, target: "control" })), []);
});
