// 宿主整页行为该不该拦：缩放一律拦（不看键表与终端，PLAN §4.39.5）、刷新、后退与查找一律拦、Backspace 只在非输入区拦、
// 文件拖放与链接 / 图片拖拽的判断；宿主行为只 preventDefault，不阻止事件继续传给终端 / 编辑器。

import assert from "node:assert/strict";
import { test } from "node:test";
import { buildKeymap, defaultKeymap } from "../keymap/resolve.ts";
import { bubbleCommands, captureCommand, type KeyContext, type KeyLike } from "./bindings.ts";
import { browserGesture, bubbleView, captureOutcome, dragsBrowserPayload, isFileDrag } from "./browser.ts";

function key(over: Partial<KeyLike>): KeyLike {
  return { key: "", code: "", ctrlKey: false, metaKey: false, altKey: false, shiftKey: false, defaultPrevented: false, ...over };
}

function ctx(over: Partial<KeyContext>): KeyContext {
  const keymap = defaultKeymap(over.mac === true ? "mac" : "linux");
  return { mac: false, keymap, dialogOpen: false, target: "other", zoomActive: false, paneActive: false, ...over };
}

function el(selectors: string[]) {
  return {
    closest(selector: string): unknown {
      const asked = selector.split(",").map((part) => part.trim());
      return selectors.some((own) => asked.includes(own)) ? {} : null;
    },
  };
}

test("page zoom keys are the browser's whether or not a terminal is shown", () => {
  for (const event of [
    key({ ctrlKey: true, key: "=", code: "Equal" }),
    key({ ctrlKey: true, key: "+", code: "NumpadAdd" }),
    key({ ctrlKey: true, key: "-", code: "Minus" }),
    key({ ctrlKey: true, key: "0", code: "Digit0" }),
  ]) {
    assert.equal(browserGesture(event, ctx({})), "zoom");
    // PLAN §4.39.2 有意变化第 1 条：终端在显示时也算（缩放命令接走时 `captureOutcome` 先返回 swallow）。
    assert.equal(browserGesture(event, ctx({ zoomActive: true })), "zoom");
  }
  // 终端缩放有 Cmd 一份；macOS 上 Ctrl+= 不是浏览器缩放，放给页面。
  assert.equal(browserGesture(key({ metaKey: true, key: "=", code: "Equal" }), ctx({ mac: true })), "zoom");
  assert.equal(browserGesture(key({ ctrlKey: true, key: "=", code: "Equal" }), ctx({ mac: true })), null);
  // Ctrl+Alt+= 不是缩放（宿主手势表里没有带 Alt 的）。
  assert.equal(browserGesture(key({ ctrlKey: true, altKey: true, key: "=", code: "Equal" }), ctx({})), null);
});

test("page zoom keys are prevented even when the zoom commands are unbound", () => {
  const unbound = ctx({ keymap: buildKeymap("linux", { zoom_in: [], zoom_out: [], zoom_reset: [] }), target: "field", zoomActive: true });
  for (const event of [
    key({ ctrlKey: true, key: "=", code: "Equal" }),
    key({ ctrlKey: true, shiftKey: true, key: "+", code: "Equal" }),
    key({ ctrlKey: true, key: "-", code: "Minus" }),
    key({ ctrlKey: true, key: "0", code: "Digit0" }),
    key({ ctrlKey: true, key: "+", code: "NumpadAdd" }),
  ]) {
    // 没有命令接走（终端里的程序照样收到这个键），宿主照样不整页缩放。
    assert.equal(captureCommand(event, unbound), null, JSON.stringify(event));
    assert.equal(captureOutcome(false, event, unbound), "prevent", JSON.stringify(event));
  }
  // 改了键也一样：原来的 Ctrl+= 不再缩放字号，宿主仍拦。
  const moved = ctx({ keymap: buildKeymap("linux", { zoom_in: ["mod+alt+="] }), zoomActive: true });
  assert.equal(captureCommand(key({ ctrlKey: true, key: "=", code: "Equal" }), moved), null);
  assert.equal(browserGesture(key({ ctrlKey: true, key: "=", code: "Equal" }), moved), "zoom");
  assert.deepEqual(captureCommand(key({ ctrlKey: true, altKey: true, key: "=", code: "Equal" }), moved), { kind: "zoom", action: "in" });
});

test("reload keys are always the browser's, in every focus target", () => {
  for (const where of ["other", "control", "field", "editable", "search"] as const) {
    assert.equal(browserGesture(key({ key: "F5" }), ctx({ target: where })), "reload");
    assert.equal(browserGesture(key({ ctrlKey: true, key: "r", code: "KeyR" }), ctx({ target: where })), "reload");
    assert.equal(browserGesture(key({ ctrlKey: true, shiftKey: true, key: "R", code: "KeyR" }), ctx({ target: where })), "reload");
    assert.equal(browserGesture(key({ ctrlKey: true, altKey: true, key: "r", code: "KeyR" }), ctx({ target: where })), null);
  }
});

test("find keys are always the host's, whether or not open_flow takes Ctrl+Shift+G", () => {
  // crew-rs#439：命令不接 Ctrl+Shift+G 的处境（弹层开着、解绑、改键、组字）下，键漏给宿主就弹出查找条。
  const find = [
    key({ ctrlKey: true, key: "f", code: "KeyF" }),
    key({ ctrlKey: true, key: "g", code: "KeyG" }),
    key({ ctrlKey: true, shiftKey: true, key: "G", code: "KeyG" }),
    key({ key: "F3", code: "F3" }),
    key({ shiftKey: true, key: "F3", code: "F3" }),
  ];
  for (const where of ["other", "control", "field", "editable", "search"] as const) {
    for (const dialogOpen of [false, true]) {
      for (const event of find) {
        assert.equal(browserGesture(event, ctx({ target: where, dialogOpen })), "find", `${where} ${dialogOpen} ${JSON.stringify(event)}`);
      }
    }
  }
  const openFlow = key({ ctrlKey: true, shiftKey: true, key: "G", code: "KeyG" });
  // 平常命令接走（吞掉）；弹层开着、解绑、改了键时命令不接，宿主照样拦。
  assert.deepEqual(captureCommand(openFlow, ctx({})), { kind: "open-flow" });
  for (const situation of [
    ctx({ dialogOpen: true }),
    ctx({ keymap: buildKeymap("linux", { open_flow: [] }) }),
    ctx({ keymap: buildKeymap("linux", { open_flow: ["mod+alt+g"] }), target: "field" }),
  ]) {
    assert.equal(captureCommand(openFlow, situation), null);
    assert.equal(captureOutcome(false, openFlow, situation), "prevent");
  }
  // 组字中命令不认，宿主照拦（Windows 输入法开着时 key 是 Process）。
  const composing = key({ ctrlKey: true, shiftKey: true, key: "Process", code: "KeyG", isComposing: true });
  assert.equal(captureCommand(composing, ctx({})), null);
  assert.equal(captureOutcome(false, composing, ctx({})), "prevent");
  // 组字中的 Backspace 是输入法删字：输入区照旧放行（xterm 的文本框算 field，CodeMirror 算 editable）。
  for (const where of ["field", "editable", "search"] as const) {
    assert.equal(browserGesture(key({ key: "Process", code: "Backspace", isComposing: true }), ctx({ target: where })), null, where);
  }
  // macOS 是 Cmd；Ctrl+F 是 CodeMirror 的 emacs 式光标右移，放给它。
  for (const event of [
    key({ metaKey: true, key: "f", code: "KeyF" }),
    key({ metaKey: true, key: "g", code: "KeyG" }),
    key({ metaKey: true, shiftKey: true, key: "g", code: "KeyG" }),
  ]) {
    assert.equal(browserGesture(event, ctx({ mac: true, target: "editable" })), "find", JSON.stringify(event));
  }
  assert.equal(browserGesture(key({ ctrlKey: true, key: "f", code: "KeyF" }), ctx({ mac: true, target: "editable" })), null);
  // 别的组合不算：Ctrl+Shift+F、Ctrl+Alt+F、Ctrl+F3。
  assert.equal(browserGesture(key({ ctrlKey: true, shiftKey: true, key: "F", code: "KeyF" }), ctx({})), null);
  assert.equal(browserGesture(key({ ctrlKey: true, altKey: true, key: "f", code: "KeyF" }), ctx({})), null);
  assert.equal(browserGesture(key({ ctrlKey: true, key: "F3", code: "F3" }), ctx({})), null);
});

/** 同 `useKeyDispatch`：捕获阶段没命令接时按 `captureOutcome` 拦宿主，冒泡阶段看 `bubbleView`。 */
function dispatch(event: KeyLike, c: KeyContext): { outcome: string; bubble: unknown[] } {
  const outcome = captureOutcome(captureCommand(event, c) !== null, event, c);
  if (outcome === "swallow") return { outcome, bubble: [] };
  const prevented = { ...event, defaultPrevented: event.defaultPrevented || outcome === "prevent" };
  return { outcome, bubble: bubbleCommands(bubbleView(prevented, outcome === "prevent"), c) };
}

test("a find key bound to a bubble command still runs it while the host is kept out", () => {
  // 评审 crew-rs#439 P0-1：捕获阶段为拦宿主设的 defaultPrevented 不能让冒泡命令以为别处处理过了。
  for (const [bound, event, command] of [
    [{ focus_search: ["mod+f"] }, key({ ctrlKey: true, key: "f", code: "KeyF" }), { kind: "focus-search" }],
    [{ help: ["f3"] }, key({ key: "F3", code: "F3" }), { kind: "help" }],
    [{ save: ["mod+g"] }, key({ ctrlKey: true, key: "g", code: "KeyG" }), { kind: "save" }],
    [{ help: ["f5"] }, key({ key: "F5", code: "F5" }), { kind: "help" }],
  ] as const) {
    const c = ctx({ keymap: buildKeymap("linux", bound) });
    assert.deepEqual(dispatch(event, c), { outcome: "prevent", bubble: [command] }, JSON.stringify(bound));
  }
  // 真被别处（编辑器、控件）处理过的键，冒泡命令照旧不抢。
  const c = ctx({ keymap: buildKeymap("linux", { focus_search: ["mod+f"] }) });
  const handled = key({ ctrlKey: true, key: "f", code: "KeyF", defaultPrevented: true });
  assert.deepEqual(bubbleCommands(bubbleView(handled, false), c), []);
  // 不改别的字段。
  const composing = key({ ctrlKey: true, key: "Process", code: "KeyF", isComposing: true, defaultPrevented: true });
  assert.deepEqual(bubbleView(composing, true), { ...composing, defaultPrevented: false });
});

test("history on Alt+arrow is blocked outside editors, Backspace only outside text editing", () => {
  assert.equal(browserGesture(key({ altKey: true, key: "ArrowLeft", code: "ArrowLeft" }), ctx({})), "history");
  assert.equal(browserGesture(key({ altKey: true, key: "ArrowRight", code: "ArrowRight" }), ctx({})), "history");
  assert.equal(browserGesture(key({ altKey: true, key: "ArrowLeft", code: "ArrowLeft" }), ctx({ target: "field" })), "history");
  // 可编辑区里 Alt+←/→ 是 CodeMirror 的按词移动，放给它（它自己 preventDefault，宿主不会后退）。
  assert.equal(browserGesture(key({ altKey: true, key: "ArrowLeft", code: "ArrowLeft" }), ctx({ target: "editable" })), null);
  assert.equal(browserGesture(key({ altKey: true, key: "ArrowRight", code: "ArrowRight" }), ctx({ target: "editable" })), null);
  for (const where of ["other", "control"] as const) {
    assert.equal(browserGesture(key({ key: "Backspace", code: "Backspace" }), ctx({ target: where })), "backspace");
  }
  for (const where of ["editable", "field", "search"] as const) {
    assert.equal(browserGesture(key({ key: "Backspace", code: "Backspace" }), ctx({ target: where })), null);
  }
  // 带修饰键的 Backspace 不是后退，放给页面（Ctrl+Backspace 删词之类）。
  assert.equal(browserGesture(key({ ctrlKey: true, key: "Backspace", code: "Backspace" }), ctx({})), null);
  // 普通按键不受影响。
  assert.equal(browserGesture(key({ key: "j", code: "KeyJ" }), ctx({})), null);
});

test("host gestures are only default-prevented so the terminal still receives the key", () => {
  // 终端 = xterm 的 textarea（target "field"）：F5 / Ctrl+R / Alt+← 都要继续往终端传，
  // xterm 收到后发 \x1b[15~ / \x12 / \x1b[1;3D；只 preventDefault 也足够让宿主不刷新、不后退。
  const terminal = ctx({ target: "field" });
  for (const event of [
    key({ key: "F5", code: "F5" }),
    key({ ctrlKey: true, key: "r", code: "KeyR" }),
    key({ altKey: true, key: "ArrowLeft", code: "ArrowLeft" }),
    // Ctrl+F 是 readline 的光标右移（\x06），查找条拦下后终端照样要收到。
    key({ ctrlKey: true, key: "f", code: "KeyF" }),
  ]) {
    assert.equal(captureOutcome(false, event, terminal), "prevent");
  }
  // 应用自己的命令照旧吞掉（Ctrl+Shift+W 不能漏给终端）。
  assert.equal(captureOutcome(true, key({ ctrlKey: true, shiftKey: true, key: "W", code: "KeyW" }), ctx({ paneActive: true })), "swallow");
  // 可编辑区的 Alt+← 不归宿主管，事件留给 CodeMirror。
  assert.equal(captureOutcome(false, key({ altKey: true, key: "ArrowLeft", code: "ArrowLeft" }), ctx({ target: "editable" })), "pass");
  // Backspace 在输入区放行；不在输入区只 preventDefault（不阻止传播）。
  assert.equal(captureOutcome(false, key({ key: "Backspace", code: "Backspace" }), ctx({ target: "search" })), "pass");
  assert.equal(captureOutcome(false, key({ key: "Backspace", code: "Backspace" }), ctx({})), "prevent");
  assert.equal(captureOutcome(false, key({ key: "j", code: "KeyJ" }), ctx({})), "pass");
});

test("a file drop carries Files; an in-app row or text drag does not", () => {
  assert.equal(isFileDrag(["Files"]), true);
  assert.equal(isFileDrag(["text/plain", "Files"]), true);
  assert.equal(isFileDrag(["application/x-moz-file"]), true);
  assert.equal(isFileDrag([]), false);
  assert.equal(isFileDrag(["text/plain"]), false);
  assert.equal(isFileDrag(["crew/row", "text/plain"]), false);
});

test("dragging a link or an image is the browser's, dragging an app row is not", () => {
  assert.equal(dragsBrowserPayload(el(["a[href]"])), true);
  assert.equal(dragsBrowserPayload(el(["img"])), true);
  assert.equal(dragsBrowserPayload(el(["a[href]", "img"])), true);
  assert.equal(dragsBrowserPayload(el(["div"])), false);
  assert.equal(dragsBrowserPayload(el(["button"])), false);
  assert.equal(dragsBrowserPayload(null), false);
});
