// 按键 → 命令：缩放热键只认那几个组合、终端聚焦时 Ctrl+S 不拦、应用快捷键在输入框和弹层里让路；
// 键从 `keymap/` 的键表来（PLAN §4.39），改键、解绑、共用键按键表分发。

import assert from "node:assert/strict";
import { test } from "node:test";
import {
  bubbleCommands,
  captureAction,
  captureCommand,
  type ChordPrefix,
  type Command,
  type KeyContext,
  type KeyLike,
  CHORD_TIMEOUT_MS,
  chordStep,
  prevents,
  tabStripScroll,
  wheelZoom,
  wheelZooms,
  bubbleMatches,
  bubblePrevents,
  recordingTakes,
  scopeApplies,
} from "./bindings.ts";
import { captureOutcome } from "./browser.ts";
import { strokeOf, type Platform } from "../keymap/chord.ts";
import { hostGestureOf, type Scope } from "../keymap/commands.ts";
import { buildKeymap, defaultKeymap, scopeApplies as shareScopeApplies, SITUATIONS, type Situation } from "../keymap/resolve.ts";

function key(over: Partial<KeyLike>): KeyLike {
  return { key: "", code: "", ctrlKey: false, metaKey: false, altKey: false, shiftKey: false, defaultPrevented: false, ...over };
}

/** 缩放命令认到的动作（捕获阶段跑的那条），不是缩放命令时 null。 */
function zoomCommand(event: KeyLike, mac: boolean): string | null {
  const command = captureCommand(event, ctx({ mac }));
  return command !== null && command.kind === "zoom" ? command.action : null;
}

/** 宿主手势表认不认它是整页缩放。 */
function hostZoom(event: KeyLike, mac: boolean): boolean {
  const platform: Platform = mac ? "mac" : "linux";
  return hostGestureOf(strokeOf(event), platform) === "zoom";
}

test("the zoom commands and the host zoom keys know Ctrl (Cmd on macOS) with = + - 0 and the keypad", () => {
  for (const [event, mac, action] of [
    [key({ ctrlKey: true, key: "=", code: "Equal" }), false, "in"],
    [key({ ctrlKey: true, key: "+", code: "Equal" }), false, "in"],
    [key({ ctrlKey: true, key: "+", code: "NumpadAdd" }), false, "in"],
    [key({ ctrlKey: true, key: "-", code: "Minus" }), false, "out"],
    [key({ ctrlKey: true, key: "-", code: "NumpadSubtract" }), false, "out"],
    [key({ ctrlKey: true, key: "0", code: "Digit0" }), false, "reset"],
    [key({ metaKey: true, key: "=", code: "Equal" }), true, "in"],
  ] as const) {
    assert.equal(zoomCommand(event, mac), action, JSON.stringify(event));
    assert.equal(hostZoom(event, mac), true, JSON.stringify(event));
  }
});

test("the zoom commands and the host zoom keys ignore everything else", () => {
  for (const [event, mac] of [
    [key({ key: "=", code: "Equal" }), false],
    [key({ ctrlKey: true, altKey: true, key: "=", code: "Equal" }), false],
    [key({ metaKey: true, key: "=", code: "Equal" }), false],
    [key({ ctrlKey: true, key: "=", code: "Equal" }), true],
    [key({ ctrlKey: true, key: "c", code: "KeyC" }), false],
    [key({ ctrlKey: true, key: "1", code: "Digit1" }), false],
  ] as const) {
    assert.equal(zoomCommand(event, mac), null, JSON.stringify(event));
    assert.equal(hostZoom(event, mac), false, JSON.stringify(event));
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

/**
 * 两步键等待中的前缀：第一步规范形的文字（`keymap/chord.ts` 的 `strokeText`）。改查表之前这里写的是 `"k"`
 * （前缀只有一种）；值换了写法，行为不变。
 */
const CTRL_K = "ctrl+k";
const CMD_K = "meta+k";

function ctx(over: Partial<KeyContext> = {}): KeyContext {
  return {
    mac: false,
    keymap: defaultKeymap(over.mac === true ? "mac" : "linux"),
    dialogOpen: false,
    target: "other",
    zoomActive: true,
    paneActive: true,
    ...over,
  };
}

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
  assert.deepEqual(bubbleCommands(key({ metaKey: true, key: "S", code: "KeyS" }), ctx({ mac: true })), [{ kind: "save" }]);
});

test("app shortcuts stay out of inputs, editors and the terminal", () => {
  for (const [k, command] of [
    ["/", { kind: "focus-search" }],
    ["?", { kind: "help" }],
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
  // 搜索框之外的 Enter 不归应用（左栏的键盘导航已删，2026-12-03）。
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
});

test("wheel zoom needs Ctrl, or Cmd on macOS", () => {
  assert.equal(wheelZooms({ ctrlKey: true, metaKey: false }, false), true);
  assert.equal(wheelZooms({ ctrlKey: false, metaKey: true }, false), false);
  assert.equal(wheelZooms({ ctrlKey: false, metaKey: true }, true), true);
  assert.equal(wheelZooms({ ctrlKey: false, metaKey: false }, true), false);
});

test("Ctrl+\\ splits the focused pane to the right", () => {
  const split = key({ ctrlKey: true, key: "\\", code: "Backslash" });
  assert.deepEqual(captureCommand(split, ctx()), { kind: "split-pane", direction: "right" });
  // 终端聚焦时也拦：Ctrl+\ 在传统编码里是 SIGQUIT（0x1c），取舍见 PLAN §4.26「快捷键」。
  assert.deepEqual(captureCommand(split, ctx({ target: "field" })), { kind: "split-pane", direction: "right" });
  assert.deepEqual(captureCommand(key({ metaKey: true, key: "\\", code: "Backslash" }), ctx({ mac: true })), {
    kind: "split-pane",
    direction: "right",
  });
  // 没有聚焦的格子、弹层开着时让出去（工作区空着时 Ctrl+\ 没有可拆的格子）。
  assert.equal(captureCommand(split, ctx({ paneActive: false })), null);
  assert.equal(captureCommand(split, ctx({ dialogOpen: true })), null);
  // Ctrl+Shift+\ 与 Ctrl+Alt+\ 不是拆格。
  assert.equal(captureCommand({ ...split, shiftKey: true }, ctx()), null);
  assert.equal(captureCommand({ ...split, altKey: true }, ctx()), null);
  assert.equal(captureCommand(key({ key: "\\", code: "Backslash" }), ctx()), null);
});

test("Ctrl+1…8 focus the Nth pane, in reading order", () => {
  for (let index = 1; index <= 8; index++) {
    assert.deepEqual(captureCommand(key({ ctrlKey: true, key: String(index), code: `Digit${index}` }), ctx()), {
      kind: "focus-pane",
      index,
    });
    assert.deepEqual(captureCommand(key({ metaKey: true, key: String(index), code: `Digit${index}` }), ctx({ mac: true })), {
      kind: "focus-pane",
      index,
    });
  }
  // VS Code 只绑主键盘 Digit1–8；9 及小键盘不算，Ctrl+9 照常发给程序。
  assert.equal(captureCommand(key({ ctrlKey: true, key: "9", code: "Digit9" }), ctx()), null);
  assert.equal(captureCommand(key({ ctrlKey: true, key: "1", code: "Numpad1" }), ctx()), null);
  assert.equal(captureCommand(key({ ctrlKey: true, shiftKey: true, key: "!", code: "Digit1" }), ctx()), null);
  assert.equal(captureCommand(key({ ctrlKey: true, altKey: true, key: "1", code: "Digit1" }), ctx()), null);
  assert.equal(captureCommand(key({ ctrlKey: true, key: "1", code: "Digit1" }), ctx({ paneActive: false })), null);
});

test("Ctrl+Alt+arrows move the focused pane to that side", () => {
  for (const [keyName, side] of [
    ["ArrowLeft", "left"],
    ["ArrowRight", "right"],
    ["ArrowUp", "up"],
    ["ArrowDown", "down"],
  ] as const) {
    assert.deepEqual(captureCommand(key({ ctrlKey: true, altKey: true, key: keyName }), ctx()), { kind: "move-pane", side }, keyName);
  }
  // macOS 上 VS Code 是 Cmd+Ctrl+箭头；crew 用 mod+Alt（Cmd+Alt），报告里列为差异。
  assert.deepEqual(captureCommand(key({ metaKey: true, altKey: true, key: "ArrowLeft" }), ctx({ mac: true })), {
    kind: "move-pane",
    side: "left",
  });
  // 只有 Ctrl+方向键、Alt+方向键都不拆：那是终端程序自己的键（Ctrl+←/→ 在 shell 里按单词跳）。
  assert.equal(captureCommand(key({ ctrlKey: true, key: "ArrowLeft" }), ctx()), null);
  assert.equal(captureCommand(key({ altKey: true, key: "ArrowLeft" }), ctx()), null);
  assert.equal(captureCommand(key({ ctrlKey: true, altKey: true, shiftKey: true, key: "ArrowLeft" }), ctx()), null);
  assert.equal(captureCommand(key({ ctrlKey: true, altKey: true, key: "ArrowLeft" }), ctx({ paneActive: false })), null);
});

test("Ctrl+K waits for a second key: Ctrl+\\ splits down, arrows focus that side", () => {
  assert.equal(CHORD_TIMEOUT_MS, 1000);
  assert.deepEqual(chordStep(key({ ctrlKey: true, key: "k", code: "KeyK" }), ctx(), null), {
    command: null,
    next: CTRL_K,
    swallow: true,
  });
  assert.deepEqual(chordStep(key({ ctrlKey: true, key: "\\", code: "Backslash" }), ctx(), CTRL_K), {
    command: { kind: "split-pane", direction: "down" },
    next: null,
    swallow: true,
  });
  assert.deepEqual(chordStep(key({ ctrlKey: true, key: "ArrowLeft" }), ctx(), CTRL_K), {
    command: { kind: "focus-side", side: "left" },
    next: null,
    swallow: true,
  });
  assert.deepEqual(chordStep(key({ metaKey: true, key: "ArrowUp" }), ctx({ mac: true }), CMD_K), {
    command: { kind: "focus-side", side: "up" },
    next: null,
    swallow: true,
  });
});

test("the Ctrl+K prefix is taken only with a focused pane and no dialog", () => {
  const prefix = key({ ctrlKey: true, key: "k", code: "KeyK" });
  // Ctrl+K 在 shell 里是杀行（readline 的 kill-line）：没东西可切、或在弹层里时不吞它。
  assert.equal(chordStep(prefix, ctx({ paneActive: false }), null).swallow, false);
  assert.equal(chordStep(prefix, ctx({ dialogOpen: true }), null).next, null);
  assert.equal(chordStep({ ...prefix, shiftKey: true }, ctx(), null).next, null);
  assert.equal(chordStep({ ...prefix, altKey: true }, ctx(), null).next, null);
  // 终端聚焦（xterm 的文本框）里也要能开始组合键：那是这个功能的主战场。
  assert.deepEqual(chordStep(prefix, ctx({ target: "field" }), null), { command: null, next: CTRL_K, swallow: true });
  assert.deepEqual(chordStep(key({ metaKey: true, key: "K", code: "KeyK" }), ctx({ mac: true }), null), {
    command: null,
    next: CMD_K,
    swallow: true,
  });
});

test("a chord that is not finished neither runs anything nor swallows the second key", () => {
  // 第二个键不是组合键的续键：这次等待作废，那个键照常走。
  assert.deepEqual(chordStep(key({ ctrlKey: true, key: "c", code: "KeyC" }), ctx(), CTRL_K), {
    command: null,
    next: null,
    swallow: false,
  });
  assert.deepEqual(chordStep(key({ key: "c", code: "KeyC" }), ctx(), CTRL_K), {
    command: null,
    next: null,
    swallow: false,
  });
  // Shift or Alt with the second key is a different combination: not a continuation.
  assert.equal(chordStep(key({ shiftKey: true, key: "ArrowLeft", code: "ArrowLeft" }), ctx(), CTRL_K).command, null);
  assert.equal(chordStep(key({ altKey: true, key: "ArrowLeft", code: "ArrowLeft" }), ctx(), CTRL_K).command, null);
  // Esc 取消并吞掉：放它进终端会关掉正在跑的程序（VS Code 同样把 Esc 排除在 chord 之外）。
  assert.deepEqual(chordStep(key({ key: "Escape" }), ctx(), CTRL_K), { command: null, next: null, swallow: true });
  // 组合键进行中弹出弹层：同样取消。
  assert.deepEqual(chordStep(key({ ctrlKey: true, key: "\\", code: "Backslash" }), ctx({ dialogOpen: true }), CTRL_K), {
    command: null,
    next: null,
    swallow: true,
  });
});

test("a bare modifier keydown keeps waiting for the chord's second key", () => {
  // 先松 Ctrl 再按 `Ctrl+\` 时，浏览器会先派一个只有 `Control` 的 keydown；它不能作废组合键。
  for (const modifier of ["Control", "Meta", "Shift", "Alt"]) {
    assert.deepEqual(chordStep(key({ key: modifier, ctrlKey: true }), ctx(), CTRL_K), {
      command: null,
      next: CTRL_K,
      swallow: false,
    });
  }
});

test("Ctrl+Shift+W closes the whole tab, Ctrl+W still reaches the program", () => {
  const close = key({ ctrlKey: true, shiftKey: true, key: "W", code: "KeyW" });
  assert.deepEqual(captureCommand(close, ctx()), { kind: "close-tab" });
  assert.deepEqual(captureCommand(close, ctx({ target: "field" })), { kind: "close-tab" });
  assert.deepEqual(captureCommand(key({ metaKey: true, shiftKey: true, key: "w", code: "KeyW" }), ctx({ mac: true })), { kind: "close-tab" });
  assert.equal(captureCommand(key({ ctrlKey: true, key: "w", code: "KeyW" }), ctx()), null);
  // 没有聚焦的格子时留给浏览器；弹层开着时让给弹层（和 Ctrl+Tab 一样，不该关掉弹层下面的标签页）。
  assert.equal(captureCommand(close, ctx({ paneActive: false })), null);
  assert.equal(captureCommand(close, ctx({ dialogOpen: true })), null);
  assert.equal(prevents({ kind: "close-tab" }), true);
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

test("j, k and Enter no longer reach the staff list from the app level", () => {
  // 左栏的键盘导航（j / k 移高亮、Enter 打开高亮）2026-12-03 按用户要求整段删除：这些键在应用层不再产生命令，
  // 也不吞掉。行拿到焦点时的 Enter / 空格由行自己的 onKeyDown 当点一下（WCAG 2.1.1，与在岗实例行一致），
  // 不经过这里，所以全局层不再有 staff-open。
  for (const k of ["j", "k", "Enter"] as const) {
    assert.deepEqual(bubbleCommands(key({ key: k }), ctx()), [], k);
    assert.deepEqual(bubbleCommands(key({ key: k }), ctx({ target: "control" })), [], `${k} on a control`);
    assert.deepEqual(bubbleCommands(key({ key: k }), ctx({ target: "search" })), k === "Enter" ? [{ kind: "search-enter" }] : [], `${k} in search`);
  }
});

test("zoom keys and the split-pane keys never take each other's keys", () => {
  for (const zoomActive of [true, false]) {
    const zoom = zoomActive ? "zoom" : "ui-zoom";
    const c = ctx({ zoomActive });
    // Ctrl+0 is zoom reset, not「focus pane 0」; Ctrl+1…8 focus a pane, never zoom.
    assert.deepEqual(captureCommand(key({ ctrlKey: true, key: "0", code: "Digit0" }), c), { kind: zoom, action: "reset" });
    assert.deepEqual(captureCommand(key({ ctrlKey: true, key: "=", code: "Equal" }), c), { kind: zoom, action: "in" });
    assert.deepEqual(captureCommand(key({ ctrlKey: true, key: "-", code: "Minus" }), c), { kind: zoom, action: "out" });
    assert.deepEqual(captureCommand(key({ ctrlKey: true, key: "1", code: "Digit1" }), c), { kind: "focus-pane", index: 1 });
    assert.deepEqual(captureCommand(key({ ctrlKey: true, key: "\\", code: "Backslash" }), c), { kind: "split-pane", direction: "right" });
  }
  // With no focused pane the split keys step aside but zoom still works (the interface zooms).
  assert.deepEqual(captureCommand(key({ ctrlKey: true, key: "0", code: "Digit0" }), ctx({ paneActive: false, zoomActive: false })), {
    kind: "ui-zoom",
    action: "reset",
  });
  // A zoom key after Ctrl+K ends the chord without being swallowed, and then zooms.
  const plus = key({ ctrlKey: true, key: "=", code: "Equal" });
  assert.deepEqual(chordStep(plus, ctx(), CTRL_K), { command: null, next: null, swallow: false });
  assert.deepEqual(captureCommand(plus, ctx()), { kind: "zoom", action: "in" });
  // Ctrl+= never starts a chord, Ctrl+K never zooms.
  assert.equal(chordStep(plus, ctx(), null).next, null);
  assert.equal(captureCommand(key({ ctrlKey: true, key: "k", code: "KeyK" }), ctx()), null);
});

/** 照 `useKeyDispatch` 的捕获阶段跑一串 keydown：先 `chordStep`，没吞掉再 `captureCommand`；返回执行了哪些命令。 */
function dispatchAll(events: KeyLike[], c: KeyContext = ctx()): Command[] {
  const commands: Command[] = [];
  let pending: ChordPrefix | null = null;
  for (const event of events) {
    const step = chordStep(event, c, pending);
    pending = step.next;
    if (step.swallow) {
      if (step.command !== null) commands.push(step.command);
      continue;
    }
    const command = captureCommand(event, c);
    if (command !== null) commands.push(command);
  }
  return commands;
}

const ctrlDown = key({ key: "Control", code: "ControlLeft", ctrlKey: true });

test("Ctrl+K then Ctrl+arrow works in two steps, Ctrl released and pressed again in between", () => {
  // Ctrl↓ K↓ (K↑ Ctrl↑：keyup 不进这里) Ctrl↓ ←↓：浏览器只派这四个 keydown。
  const twoSteps = [ctrlDown, key({ key: "k", code: "KeyK", ctrlKey: true }), ctrlDown, key({ key: "ArrowLeft", code: "ArrowLeft", ctrlKey: true })];
  assert.deepEqual(dispatchAll(twoSteps), [{ kind: "focus-side", side: "left" }]);
  // 按住 Ctrl 时的自动重复（一串 Control keydown）同样不取消。
  const held = [ctrlDown, key({ key: "k", code: "KeyK", ctrlKey: true }), ctrlDown, ctrlDown, ctrlDown, key({ key: "\\", code: "Backslash", ctrlKey: true })];
  assert.deepEqual(dispatchAll(held), [{ kind: "split-pane", direction: "down" }]);
});

test("after Ctrl+K the second key works with Ctrl released: a bare arrow or backslash", () => {
  // 真机记录（2026-12-03，用户手测）：Ctrl↓ K↓ Ctrl↑，然后单按 →：第二个键不带 Ctrl。
  const ctrlK = key({ key: "k", code: "KeyK", ctrlKey: true });
  assert.deepEqual(dispatchAll([ctrlDown, ctrlK, key({ key: "ArrowRight", code: "ArrowRight" })]), [{ kind: "focus-side", side: "right" }]);
  assert.deepEqual(dispatchAll([ctrlDown, ctrlK, key({ key: "\\", code: "Backslash" })]), [{ kind: "split-pane", direction: "down" }]);
  // macOS: Cmd+K, then a bare arrow; Ctrl+arrow there is a different combination.
  const cmdK = key({ key: "k", code: "KeyK", metaKey: true });
  const mac = ctx({ mac: true });
  assert.deepEqual(dispatchAll([cmdK, key({ key: "ArrowUp", code: "ArrowUp" })], mac), [{ kind: "focus-side", side: "up" }]);
  assert.equal(chordStep(key({ key: "ArrowUp", code: "ArrowUp", ctrlKey: true }), mac, CMD_K).command, null);
  // Without the prefix a bare arrow is just an arrow for the terminal.
  assert.deepEqual(dispatchAll([key({ key: "ArrowRight", code: "ArrowRight" })]), []);
});

test("with an IME on, keys reported as Process still match by their physical code", () => {
  // Windows 上开着输入法（英文状态也一样）时，Chromium 可能把键报成 key "Process"（keyCode 229），只有 code 可信。
  const ime = (code: string, ctrlKey = true) => key({ key: "Process", code, ctrlKey });
  assert.deepEqual(dispatchAll([ime("ControlLeft"), ime("KeyK"), ime("ControlLeft"), ime("ArrowRight")]), [{ kind: "focus-side", side: "right" }]);
  assert.deepEqual(dispatchAll([ime("KeyK"), ime("ArrowUp")]), [{ kind: "focus-side", side: "up" }]);
  assert.deepEqual(dispatchAll([ime("KeyK"), ime("Backslash")]), [{ kind: "split-pane", direction: "down" }]);
  assert.deepEqual(dispatchAll([key({ key: "Process", code: "ArrowLeft", ctrlKey: true, altKey: true })]), [{ kind: "move-pane", side: "left" }]);
  assert.deepEqual(dispatchAll([ime("Backslash")]), [{ kind: "split-pane", direction: "right" }]);
  assert.deepEqual(dispatchAll([ime("Digit2")]), [{ kind: "focus-pane", index: 2 }]);
  // Esc reported as Process still cancels the chord and is swallowed.
  assert.deepEqual(chordStep(key({ key: "Process", code: "Escape" }), ctx(), CTRL_K), { command: null, next: null, swallow: true });
});

test("keypad arrows with NumLock off still count, keypad digits do not", () => {
  assert.deepEqual(dispatchAll([key({ key: "k", code: "KeyK", ctrlKey: true }), key({ key: "ArrowLeft", code: "Numpad4", ctrlKey: true })]), [
    { kind: "focus-side", side: "left" },
  ]);
  assert.deepEqual(dispatchAll([key({ key: "k", code: "KeyK", ctrlKey: true }), key({ key: "4", code: "Numpad4", ctrlKey: true })]), []);
});

test("Ctrl+Shift+G opens the team flow, also from a terminal and with no pane", () => {
  const g = key({ ctrlKey: true, shiftKey: true, key: "G", code: "KeyG" });
  assert.deepEqual(captureCommand(g, ctx()), { kind: "open-flow" });
  assert.deepEqual(captureCommand(g, ctx({ target: "field", zoomActive: true })), { kind: "open-flow" });
  assert.deepEqual(captureCommand(g, ctx({ paneActive: false })), { kind: "open-flow" });
  assert.deepEqual(captureCommand(key({ metaKey: true, shiftKey: true, key: "g", code: "KeyG" }), ctx({ mac: true })), { kind: "open-flow" });
  // With an IME the key may read Process: the code still names it.
  assert.deepEqual(captureCommand(key({ ctrlKey: true, shiftKey: true, key: "Process", code: "KeyG" }), ctx()), { kind: "open-flow" });
  // Ctrl+G (no Shift) still reaches the program; a dialog keeps the key.
  assert.equal(captureCommand(key({ ctrlKey: true, key: "g", code: "KeyG" }), ctx()), null);
  assert.equal(captureCommand(g, ctx({ dialogOpen: true })), null);
  assert.equal(captureCommand({ ...g, altKey: true }, ctx()), null);
  assert.equal(prevents({ kind: "open-flow" }), true);
});

// —— PLAN §4.39：按键表分发（改键、解绑、共用键）与有意的三处行为变化 ——

/** 用 `overrides` 改过的键表（KB2 的 `[keys]` 走同一个入口）。 */
function custom(overrides: Record<string, string[]>, over: Partial<KeyContext> = {}): KeyContext {
  return ctx({ keymap: buildKeymap(over.mac === true ? "mac" : "linux", overrides), ...over });
}

const sidebarKey = key({ ctrlKey: true, shiftKey: true, key: "B", code: "KeyB" });

test("the sidebar shortcut toggles from the app and is swallowed before reaching the terminal", () => {
  const command = { kind: "toggle-sidebar" };
  assert.deepEqual(captureCommand(sidebarKey, ctx({ paneActive: false })), command);
  const terminal = ctx({ target: "field", zoomActive: true });
  const executed: Command[] = [];
  const handled = captureAction(captureCommand(sidebarKey, terminal), (next) => {
    executed.push(next);
    return true;
  });
  assert.deepEqual(executed, [command]);
  assert.equal(captureOutcome(handled, sidebarKey, terminal), "swallow");
  assert.deepEqual(captureCommand({ ...sidebarKey, ctrlKey: false, metaKey: true }, ctx({ mac: true })), command);
  assert.equal(captureCommand(sidebarKey, ctx({ mac: true })), null);
  assert.equal(captureCommand(sidebarKey, ctx({ dialogOpen: true })), null);
  assert.equal(captureCommand({ ...sidebarKey, shiftKey: false, key: "b" }, terminal), null);
  assert.deepEqual(captureCommand({ ...sidebarKey, shiftKey: false, altKey: true, key: "b" }, terminal), { kind: "toggle-rail" });
});

test("rebinding the sidebar shortcut captures the new key and releases the old one", () => {
  const terminal = custom({ toggle_sidebar: ["mod+shift+y"] }, { target: "field", zoomActive: true });
  const newKey = { ...sidebarKey, key: "Y", code: "KeyY" };
  assert.deepEqual(captureCommand(newKey, terminal), { kind: "toggle-sidebar" });
  assert.equal(captureCommand(sidebarKey, terminal), null);
  assert.deepEqual(chordStep(sidebarKey, terminal, null), { command: null, next: null, swallow: false });
  assert.deepEqual(bubbleCommands(sidebarKey, terminal), []);
});

test("a rebound new tab key is captured and the old one reaches the program", () => {
  const c = custom({ new_shell_tab: ["mod+t"] }, { target: "field" });
  assert.deepEqual(captureCommand(key({ ctrlKey: true, key: "t", code: "KeyT" }), c), { kind: "new-tab" });
  assert.equal(captureCommand(key({ ctrlKey: true, shiftKey: true, key: "T", code: "KeyT" }), c), null);
  assert.deepEqual(chordStep(key({ ctrlKey: true, shiftKey: true, key: "T", code: "KeyT" }), c, null), { command: null, next: null, swallow: false });
});

test("an unbound pane key reaches the terminal", () => {
  const c = custom({ focus_pane_8: [] }, { target: "field" });
  assert.equal(captureCommand(key({ ctrlKey: true, key: "8", code: "Digit8" }), c), null);
  assert.deepEqual(captureCommand(key({ ctrlKey: true, key: "7", code: "Digit7" }), c), { kind: "focus-pane", index: 7 });
});

test("a user chord prefix waits like Ctrl+K", () => {
  const c = custom({ split_down: ["mod+j mod+-"] });
  const ctrlJ = key({ ctrlKey: true, key: "j", code: "KeyJ" });
  assert.deepEqual(chordStep(ctrlJ, c, null), { command: null, next: "ctrl+j", swallow: true });
  assert.deepEqual(dispatchAll([ctrlJ, key({ key: "-", code: "Minus" })], c), [{ kind: "split-pane", direction: "down" }]);
  assert.deepEqual(dispatchAll([ctrlJ, ctrlDown, key({ ctrlKey: true, key: "-", code: "Minus" })], c), [{ kind: "split-pane", direction: "down" }]);
  // 只在范围成立时等：没有聚焦格时 Ctrl+J 照常发给程序。
  assert.deepEqual(chordStep(ctrlJ, custom({ split_down: ["mod+j mod+-"] }, { paneActive: false }), null).swallow, false);
  // 原来的 Ctrl+K Ctrl+\ 不再向下拆：等待作废，第二个键照常走成「向右拆」。Ctrl+K 仍是聚焦相邻格的前缀。
  assert.deepEqual(dispatchAll([key({ ctrlKey: true, key: "k", code: "KeyK" }), key({ ctrlKey: true, key: "\\", code: "Backslash" })], c), [
    { kind: "split-pane", direction: "right" },
  ]);
  assert.deepEqual(dispatchAll([key({ ctrlKey: true, key: "k", code: "KeyK" }), key({ key: "ArrowUp", code: "ArrowUp" })], c), [{ kind: "focus-side", side: "up" }]);
});

test("a user key on a bubble-phase command prevents the default", () => {
  const c = custom({ help: ["ctrl+p"] });
  const ctrlP = key({ ctrlKey: true, key: "p", code: "KeyP" });
  assert.deepEqual(bubbleMatches(ctrlP, c), [{ command: { kind: "help" }, user: true }]);
  assert.equal(captureCommand(ctrlP, c), null);
  // 默认的 `?` 照旧不拦（`prevents` 对 help 是 false），用户写的键一律拦（`user`）。
  const [user] = bubbleMatches(ctrlP, c);
  assert.ok(user !== undefined && bubblePrevents(user));
  const [plain] = bubbleMatches(key({ key: "?", shiftKey: true }), ctx());
  assert.deepEqual(plain, { command: { kind: "help" }, user: false });
  assert.ok(plain !== undefined && !bubblePrevents(plain));
  // 默认键照旧看 `prevents`：默认的保存键拦。
  const [save] = bubbleMatches(key({ ctrlKey: true, key: "s", code: "KeyS" }), ctx());
  assert.ok(save !== undefined && bubblePrevents(save));
});

test("on a shared key the pane command runs with a focused pane and the app command without one", () => {
  const c = custom({ close_tab: ["mod+shift+t"] });
  const shiftT = key({ ctrlKey: true, shiftKey: true, key: "T", code: "KeyT" });
  assert.deepEqual(captureCommand(shiftT, c), { kind: "close-tab" });
  assert.deepEqual(captureCommand(shiftT, { ...c, paneActive: false }), { kind: "new-tab" });
  // 原来的 Ctrl+Shift+W 不再关标签页。
  assert.equal(captureCommand(key({ ctrlKey: true, shiftKey: true, key: "W", code: "KeyW" }), c), null);
});

test("Ctrl+Shift+S does not save and Ctrl+Shift+0 does not reset the zoom", () => {
  // PLAN §4.39.2 有意变化第 3 条：带 Ctrl / Alt / Cmd 的键 Shift 要完全一致。
  assert.deepEqual(bubbleCommands(key({ ctrlKey: true, shiftKey: true, key: "S", code: "KeyS" }), ctx()), []);
  assert.equal(captureCommand(key({ ctrlKey: true, shiftKey: true, key: ")", code: "Digit0" }), ctx()), null);
  assert.equal(captureCommand(key({ ctrlKey: true, shiftKey: true, key: "0", code: "Numpad0" }), ctx()), null);
  // 宿主照样拦，不会整页缩放（宿主手势表比缩放命令宽）。
  assert.equal(hostGestureOf(strokeOf(key({ ctrlKey: true, shiftKey: true, key: ")", code: "Digit0" })), "linux"), "zoom");
});

test("an IME composition runs no command", () => {
  // PLAN §4.39.2 有意变化第 4 条。
  const composing = { isComposing: true };
  assert.equal(captureCommand(key({ ctrlKey: true, key: "=", code: "Equal", ...composing }), ctx()), null);
  assert.deepEqual(bubbleCommands(key({ ctrlKey: true, key: "s", code: "KeyS", ...composing }), ctx()), []);
  assert.deepEqual(bubbleCommands(key({ key: "/", code: "Slash", ...composing }), ctx()), []);
  assert.deepEqual(chordStep(key({ ctrlKey: true, key: "k", code: "KeyK", ...composing }), ctx(), null).next, null);
});

test("page commands skip keys a control already handled", () => {
  // PLAN §4.39.2 有意变化第 6 条：列表、按钮先处理过（preventDefault）的 `/` `?` 不抢。
  assert.deepEqual(bubbleCommands(key({ key: "/", defaultPrevented: true }), ctx()), []);
  assert.deepEqual(bubbleCommands(key({ key: "?", defaultPrevented: true }), ctx({ target: "control" })), []);
  assert.deepEqual(bubbleCommands(key({ key: "/" }), ctx({ target: "control" })), [{ kind: "focus-search" }]);
});

test("a punctuation key matches the typed character first: Ctrl and + zooms in on a Nordic keyboard", () => {
  // 北欧（瑞典 / 挪威 / 丹麦 / 芬兰）：+ 在美式 - 的位置，- 在美式 / 的位置（KB1 评审 P1-1）。
  assert.deepEqual(captureCommand(key({ ctrlKey: true, key: "+", code: "Minus" }), ctx()), { kind: "zoom", action: "in" });
  assert.deepEqual(captureCommand(key({ ctrlKey: true, key: "-", code: "Slash" }), ctx()), { kind: "zoom", action: "out" });
  // 德语：单独的 + 键在美式 ] 的位置；# 键在美式 \ 的位置，# 没有命令，照旧认成 Ctrl+\ 向右拆。
  assert.deepEqual(captureCommand(key({ ctrlKey: true, key: "+", code: "BracketRight" }), ctx()), { kind: "zoom", action: "in" });
  assert.deepEqual(captureCommand(key({ ctrlKey: true, key: "#", code: "Backslash" }), ctx()), { kind: "split-pane", direction: "right" });
  // 瑞士德语：+ 是 Shift+1。
  assert.deepEqual(captureCommand(key({ ctrlKey: true, shiftKey: true, key: "+", code: "Digit1" }), ctx()), { kind: "zoom", action: "in" });
  // 美式键盘不变：Ctrl+= 放大、Ctrl+- 缩小、Ctrl+Shift+= 放大。
  assert.deepEqual(captureCommand(key({ ctrlKey: true, key: "=", code: "Equal" }), ctx()), { kind: "zoom", action: "in" });
  assert.deepEqual(captureCommand(key({ ctrlKey: true, key: "-", code: "Minus" }), ctx()), { kind: "zoom", action: "out" });
  assert.deepEqual(captureCommand(key({ ctrlKey: true, shiftKey: true, key: "+", code: "Equal" }), ctx()), { kind: "zoom", action: "in" });
  // 宿主手势表跟着命令的默认键：北欧的 Ctrl 加 + 宿主照拦。
  assert.equal(hostGestureOf(strokeOf(key({ ctrlKey: true, key: "+", code: "Minus" })), "linux"), "zoom");
  assert.equal(hostGestureOf(strokeOf(key({ ctrlKey: true, shiftKey: true, key: "+", code: "Digit1" })), "linux"), "zoom");
});

test("Dvorak Ctrl+O on the physical S key saves, and the S key still does", () => {
  // PLAN §4.39.2 有意变化第 7 条：字母按物理键优先，Dvorak 上 code KeyS（打出 o）也认成 Ctrl+S。
  assert.deepEqual(bubbleCommands(key({ ctrlKey: true, key: "o", code: "KeyS" }), ctx()), [{ kind: "save" }]);
  assert.deepEqual(bubbleCommands(key({ ctrlKey: true, key: "s", code: "Semicolon" }), ctx()), [{ kind: "save" }]);
});

test("while recording every key but Esc, Tab and Enter goes to the recorder and no command runs", () => {
  const recording = ctx({ recording: true, dialogOpen: true, target: "control" });
  const taken = [
    key({ ctrlKey: true, shiftKey: true, key: "T", code: "KeyT" }),
    key({ ctrlKey: true, key: "=", code: "Equal" }),
    key({ ctrlKey: true, key: "k", code: "KeyK" }),
    key({ ctrlKey: true, key: "s", code: "KeyS" }),
    key({ key: "F5", code: "F5" }),
    key({ key: "?", code: "Slash", shiftKey: true }),
    key({ key: "a", code: "KeyA" }),
    key({ ctrlKey: true, key: "Enter", code: "Enter" }),
    key({ altKey: true, key: "Tab", code: "Tab" }),
    key({ key: "Control", code: "ControlLeft", ctrlKey: true }),
  ];
  for (const event of taken) {
    assert.equal(recordingTakes(event, recording), true, event.code);
    // 吞掉、交给录制框；等着的前缀作废，不跑任何命令（缩放是全局范围，弹层开着也会跑——录制时不跑）。
    assert.deepEqual(chordStep(event, recording, null), { command: null, next: null, swallow: true, record: true }, event.code);
    assert.deepEqual(chordStep(event, recording, CTRL_K), { command: null, next: null, swallow: true, record: true }, event.code);
    assert.equal(captureCommand(event, recording), null, event.code);
    assert.deepEqual(bubbleMatches(event, recording), [], event.code);
  }
  // Esc 取消、Tab / Shift+Tab 走焦点、Enter 保存：照常走给对话框。
  for (const event of [
    key({ key: "Escape", code: "Escape" }),
    key({ key: "Tab", code: "Tab" }),
    key({ key: "Tab", code: "Tab", shiftKey: true }),
    key({ key: "Enter", code: "Enter" }),
  ]) {
    assert.equal(recordingTakes(event, recording), false, event.code);
    assert.notEqual(chordStep(event, recording, null).record, true, event.code);
  }
  // 没在录（录制框没登记、或焦点不在它上面）：照常分发。
  const zoom = key({ ctrlKey: true, key: "=", code: "Equal" });
  assert.equal(recordingTakes(zoom, ctx({ dialogOpen: true })), false);
  assert.deepEqual(captureCommand(zoom, ctx({ dialogOpen: true })), { kind: "zoom", action: "in" });
});

test("dispatch and the share description agree on every scope in every situation", () => {
  // 处境 → 分发的处境（`page` 范围看 `defaultPrevented`，这里取没被处理过的）。
  const contextOf: Record<Situation, Partial<KeyContext>> = {
    overlay: { dialogOpen: true, paneActive: true, target: "other" },
    pane_typing: { paneActive: true, target: "field" },
    pane_elsewhere: { paneActive: true, target: "other" },
    no_pane_typing: { paneActive: false, target: "field" },
    no_pane_elsewhere: { paneActive: false, target: "other" },
  };
  const scopes: readonly Scope[] = ["global", "app", "pane", "page", "content"];
  for (const scope of scopes) {
    for (const situation of SITUATIONS) {
      assert.equal(scopeApplies(scope, key({}), ctx(contextOf[situation])), shareScopeApplies(scope, situation), `${scope} in ${situation}`);
    }
  }
});

test("the configurable right-rail shortcut works with no pane and inside a terminal", () => {
  const b = key({ ctrlKey: true, altKey: true, key: "b", code: "KeyB" });
  assert.deepEqual(captureCommand(b, custom({})), { kind: "toggle-rail" });
  assert.deepEqual(captureCommand(b, custom({}, { paneActive: false, target: "field" })), { kind: "toggle-rail" });
  assert.deepEqual(captureCommand(key({ ctrlKey: true, altKey: true, key: "y", code: "KeyY" }), custom({ toggle_rail: ["ctrl+alt+y"] })), { kind: "toggle-rail" });
  assert.deepEqual(captureCommand(b, custom({ toggle_rail: ["ctrl+alt+b"] })), { kind: "toggle-rail" });
  assert.deepEqual(captureCommand(b, custom({ toggle_rail: [], toggle_sidebar: ["ctrl+alt+b"] })), { kind: "toggle-sidebar" });
  assert.equal(captureCommand(b, custom({}, { dialogOpen: true })), null);
});
