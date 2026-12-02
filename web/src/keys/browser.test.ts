// 宿主整页行为该不该拦：缩放只在终端不接手时拦、刷新与后退一律拦、Backspace 只在非输入区拦、
// 文件拖放与链接 / 图片拖拽的判断；宿主行为只 preventDefault，不阻止事件继续传给终端 / 编辑器。

import assert from "node:assert/strict";
import { test } from "node:test";
import { type KeyContext, type KeyLike } from "./bindings.ts";
import { browserGesture, captureOutcome, dragsBrowserPayload, isFileDrag } from "./browser.ts";

function key(over: Partial<KeyLike>): KeyLike {
  return { key: "", code: "", ctrlKey: false, metaKey: false, altKey: false, shiftKey: false, defaultPrevented: false, ...over };
}

function ctx(over: Partial<KeyContext>): KeyContext {
  return { mac: false, dialogOpen: false, target: "other", zoomActive: false, inStaffList: false, paneActive: false, ...over };
}

function el(selectors: string[]) {
  return {
    closest(selector: string): unknown {
      const asked = selector.split(",").map((part) => part.trim());
      return selectors.some((own) => asked.includes(own)) ? {} : null;
    },
  };
}

test("page zoom is the browser's when no terminal takes the keys, and left alone when one does", () => {
  for (const event of [
    key({ ctrlKey: true, key: "=", code: "Equal" }),
    key({ ctrlKey: true, key: "+", code: "NumpadAdd" }),
    key({ ctrlKey: true, key: "-", code: "Minus" }),
    key({ ctrlKey: true, key: "0", code: "Digit0" }),
  ]) {
    assert.equal(browserGesture(event, ctx({})), "zoom");
    assert.equal(browserGesture(event, ctx({ zoomActive: true })), null);
  }
  // 终端缩放有 Cmd 一份；macOS 上 Ctrl+= 不是浏览器缩放，放给页面。
  assert.equal(browserGesture(key({ metaKey: true, key: "=", code: "Equal" }), ctx({ mac: true })), "zoom");
  assert.equal(browserGesture(key({ ctrlKey: true, key: "=", code: "Equal" }), ctx({ mac: true })), null);
  // Ctrl+Alt+= 不是缩放（`zoomAction` 排除 Alt）。
  assert.equal(browserGesture(key({ ctrlKey: true, altKey: true, key: "=", code: "Equal" }), ctx({})), null);
});

test("reload keys are always the browser's, in every focus target", () => {
  for (const where of ["other", "control", "field", "editable", "search"] as const) {
    assert.equal(browserGesture(key({ key: "F5" }), ctx({ target: where })), "reload");
    assert.equal(browserGesture(key({ ctrlKey: true, key: "r", code: "KeyR" }), ctx({ target: where })), "reload");
    assert.equal(browserGesture(key({ ctrlKey: true, shiftKey: true, key: "R", code: "KeyR" }), ctx({ target: where })), "reload");
    assert.equal(browserGesture(key({ ctrlKey: true, altKey: true, key: "r", code: "KeyR" }), ctx({ target: where })), null);
  }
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
