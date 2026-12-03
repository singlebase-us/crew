// 窗口按钮的判断逻辑（PLAN §4.12「窗口控制」，2026-12-02 用户拍板）。
//
// 只有桌面外壳的 `crew` 窗口才画按钮、才把顶栏当拖动区：外壳注入的
// `get_desktop` 回复的 `frame === "custom"`（`api/desktop.ts`）且 `window.__TAURI__.window.getCurrentWindow()`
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
  press,
  readMaximized,
  windowApi,
  windowButtons,
  type WindowApi,
} from "./windowButtons.ts";

const frame = { frame: "custom" };
const win = () => ({
  minimize() {},
  toggleMaximize() {},
  close() {},
  isMaximized: () => Promise.resolve(false),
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

test("the buttons need all four window methods", () => {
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
        getCurrentWindow: () => ({ minimize() {}, toggleMaximize() {}, close() {} }),
      },
    }),
    null,
    "a window without isMaximized() cannot show Restore",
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
  }, false);
  assert.deepEqual(labels, {
    minimize: "Minimize",
    maximize: "Maximize",
    close: "Close",
  });
  assert.deepEqual(seen, ["Minimize", "Maximize", "Close"]);
});

test("the maximize button reads Restore while the window is maximized", () => {
  assert.equal(buttonLabels((key) => key, true).maximize, "Restore");
  assert.equal(buttonLabels((key) => key, false).maximize, "Maximize");
});

test("readMaximized passes the shell's answer through and gives null on anything else", async () => {
  const answer = (value: unknown): WindowApi => ({ ...win(), isMaximized: () => value });
  assert.equal(await readMaximized(answer(Promise.resolve(true))), true);
  assert.equal(await readMaximized(answer(Promise.resolve(false))), false);
  assert.equal(await readMaximized(answer(Promise.resolve("yes"))), null);
  assert.equal(
    await readMaximized(answer(Promise.reject(new Error("window.is_maximized not allowed")))),
    null,
    "a refused permission keeps the button as it is instead of breaking the page",
  );
  const throwing: WindowApi = {
    ...win(),
    isMaximized: () => {
      throw new Error("gone");
    },
  };
  assert.equal(await readMaximized(throwing), null);
});

test("a failed window command is logged, not left as an unhandled rejection", async (t) => {
  const warn = t.mock.method(console, "warn", () => {});
  let calls = 0;
  await press(() => {
    calls += 1;
    return Promise.resolve();
  });
  assert.equal(calls, 1);
  assert.equal(warn.mock.callCount(), 0);
  // `press` resolves even when the command rejects or throws: nothing escapes to `unhandledrejection`.
  await press(() => Promise.reject(new Error("window.close not allowed")));
  await press(() => {
    throw new Error("sync failure");
  });
  assert.equal(warn.mock.callCount(), 2);
});

test("the top bar takes its drag attribute from the shell data, not a constant", () => {
  // 骨架屏（连 serve 时的首帧）画同一条顶栏，规则一样。
  for (const file of ["./Topbar.tsx", "./Skeleton.tsx"]) {
    const source = readFileSync(new URL(file, import.meta.url), "utf8");
    assert.match(source, /data-tauri-drag-region=\{dragRegion\(/u, `${file} must ask dragRegion()`);
    assert.equal(/data-tauri-drag-region="deep"/u.test(source), false, `${file} has a constant drag region`);
    assert.match(source, /windowButtons\(/u, `${file} must gate the frame on the shell data`);
  }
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
