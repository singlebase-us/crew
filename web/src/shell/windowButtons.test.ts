// 窗口按钮的判断逻辑（PLAN §4.12「窗口控制」，2026-12-02 用户拍板）。
//
// 只有桌面外壳的 `crew` 窗口才画按钮、才把顶栏当拖动区：外壳注入的
// `window.__CREW_DESKTOP__.frame === "custom"` 且 `window.__TAURI__.window.getCurrentWindow()`
// 真的给出三个方法。两个条件缺一个就不画——浏览器里没有外壳数据，旧外壳没有 `frame`，
// 都不该给用户看按了没用的按钮。
//
// 仓库没有 DOM 测试环境（PLAN §2 不为测试引入 jsdom），所以除了纯函数，还有一条源码级断言：
// `Topbar.tsx` 的拖动属性必须来自 `dragRegion()`，不能写成常量 `"deep"`——写死会让浏览器里
// 的顶栏也变成拖动区（属性没有害处，但一旦 `__TAURI__` 意外存在就会抢掉标签的点击）。

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";

import {
  buttonLabels,
  customFrame,
  dragRegion,
  windowApi,
  windowButtons,
} from "./windowButtons.ts";

const frame = { frame: "custom" };
const win = () => ({
  minimize() {},
  toggleMaximize() {},
  close() {},
});
const tauri = { window: { getCurrentWindow: win } };

test("a page outside the desktop shell gets no window buttons", () => {
  assert.equal(customFrame(undefined), false);
  assert.equal(customFrame(null), false);
  assert.equal(customFrame({}), false);
  assert.equal(customFrame({ frame: "native" }), false);
  assert.equal(customFrame({ frame: "custom" }), true);
  // 外壳数据在、但没有 Tauri 全局（例如被 CSP 挡掉）：照样不画。
  assert.equal(windowButtons(frame, undefined), null);
  assert.equal(windowButtons(frame, {}), null);
  assert.equal(windowButtons(frame, { window: {} }), null);
});

test("the buttons need all three window methods", () => {
  assert.equal(windowApi({ window: { getCurrentWindow: () => ({}) } }), null);
  assert.equal(
    windowApi({
      window: { getCurrentWindow: () => ({ minimize() {}, toggleMaximize() {} }) },
    }),
    null,
    "a window without close() cannot drive the title bar",
  );
  assert.equal(
    windowApi({
      window: {
        getCurrentWindow: () => {
          throw new Error("no window");
        },
      },
    }),
    null,
    "a throwing getCurrentWindow must not break the whole page",
  );
  assert.ok(windowApi(tauri) !== null);
  assert.ok(windowButtons(frame, tauri) !== null);
});

test("the drag region only exists where the buttons do", () => {
  assert.equal(dragRegion(frame, tauri), "deep");
  assert.equal(dragRegion(frame, undefined), undefined);
  assert.equal(dragRegion(undefined, tauri), undefined);
});

test("button labels come from the dictionary", () => {
  const seen: string[] = [];
  const labels = buttonLabels((key) => {
    seen.push(key);
    return key;
  });
  assert.deepEqual(labels, {
    minimize: "Minimize",
    maximize: "Maximize",
    close: "Close",
  });
  assert.deepEqual(seen, ["Minimize", "Maximize", "Close"]);
});

test("the top bar takes its drag attribute from the shell data, not a constant", () => {
  const topbar = readFileSync(new URL("./Topbar.tsx", import.meta.url), "utf8");
  assert.match(
    topbar,
    /data-tauri-drag-region=\{dragRegion\(/u,
    "the top bar must ask dragRegion(), or a browser page becomes a drag region",
  );
  assert.equal(
    /data-tauri-drag-region="deep"/u.test(topbar),
    false,
    "a constant drag region would also apply outside the desktop shell",
  );
  assert.match(
    topbar,
    /windowButtons\(/u,
    "the window buttons must be gated on the shell data too",
  );
  // 标签条要排除在拖动区之外，否则标签的 HTML5 拖拽会被窗口拖动抢走。
  const sheetBar = readFileSync(
    new URL("../workspace/view/SheetBar.tsx", import.meta.url),
    "utf8",
  );
  assert.match(sheetBar, /data-tauri-drag-region="false"/u);
});
