// 终端配色与格子尺寸告诉 hc（PLAN §4.23 第 8a 条、§4.26「C 终端配色告诉 hc」）。

import assert from "node:assert/strict";
import { test } from "node:test";
import { devicePixels, displayMessage, displayOf, displayParams, hexColor, refitFrames } from "./display.ts";
import { streamPath } from "./size.ts";

test("theme colours become #rrggbb, and a colour with transparency is left out", () => {
  assert.equal(hexColor("#FFFFFF"), "#ffffff");
  assert.equal(hexColor("#abc"), "#aabbcc");
  assert.equal(hexColor("#282c34ff"), "#282c34");
  assert.equal(hexColor("rgb(40, 44, 52)"), "#282c34");
  assert.equal(hexColor("rgba(40, 44, 52, 1)"), "#282c34");
  // 带透明度的、认不出来的：不报，让 hc 用默认值。
  assert.equal(hexColor("#28282880"), null);
  assert.equal(hexColor("rgba(0, 0, 0, 0.5)"), null);
  assert.equal(hexColor("transparent"), null);
  assert.equal(hexColor("rgb(300, 0, 0)"), null);
  assert.equal(hexColor(undefined), null);
});

test("the cell size is CSS pixels times devicePixelRatio, rounded, within 1 to 1000", () => {
  assert.equal(devicePixels(7.8, 1), 8);
  assert.equal(devicePixels(7.8, 1.25), 10);
  assert.equal(devicePixels(16.5, 2), 33);
  assert.equal(devicePixels(0, 2), null);
  assert.equal(devicePixels(600, 2), null);
  assert.equal(devicePixels(Number.NaN, 1), null);
  const display = displayOf({ foreground: "#24292e", background: "#FFFFFF", cursor: "rgba(0,0,0,0.4)" }, { width: 7.8, height: 17 }, 1.25);
  // 光标色带透明度：不带那一项。
  assert.deepEqual(display, { fg: "#24292e", bg: "#ffffff", cell: [10, 21] });
  // 还没排版（量不出格子）：只报颜色。
  assert.deepEqual(displayOf({ background: "#000" }, null, 1), { bg: "#000000" });
});

test("the handshake carries the display as query parameters with # encoded as %23", () => {
  const params = displayParams({ fg: "#24292e", bg: "#ffffff", cursor: "#044289", cell: [10, 21] });
  assert.equal(
    streamPath("t1", { cols: 80, rows: 24 }, 5000, params),
    "/api/terminals/t1/ws?cols=80&rows=24&history=5000&fg=%2324292e&bg=%23ffffff&cursor=%23044289&cell=10x21",
  );
  // 一项都没有时与今天逐字相同（服务端此时的 attach 请求也与今天相同）。
  assert.equal(streamPath("t1", { cols: 80, rows: 24 }, 5000, displayParams({})), "/api/terminals/t1/ws?cols=80&rows=24&history=5000");
});

test("a display frame goes out only when something changed, and always with every known key", () => {
  const dark = { fg: "#abb2bf", bg: "#282c34", cursor: "#528bff", cell: [8, 17] as [number, number] };
  assert.equal(displayMessage(dark, { ...dark, cell: [8, 17] }), null);
  // 只换了背景：照样把全部已知的键一起发（hc 按这次的值替换之前的）。
  const light = { ...dark, bg: "#ffffff" };
  assert.equal(displayMessage(dark, light), '{"display":{"fg":"#abb2bf","bg":"#ffffff","cursor":"#528bff","cell":[8,17]}}');
  // 第一次（握手时没带）也发；一个键都没有不发（服务端要求至少一个）。
  assert.equal(displayMessage(null, { bg: "#ffffff" }), '{"display":{"bg":"#ffffff"}}');
  assert.equal(displayMessage(null, {}), null);
});

test("a font size change sends the display before the size frame", () => {
  const before = { display: { bg: "#ffffff", cell: [8, 17] as [number, number] }, size: { cols: 120, rows: 40 } };
  const bigger = { display: { bg: "#ffffff", cell: [10, 21] as [number, number] }, size: { cols: 96, rows: 32 } };
  assert.deepEqual(refitFrames(before, bigger), ['{"display":{"bg":"#ffffff","cell":[10,21]}}', '{"cols":96,"rows":32}']);
  // 只是面板变大（格子没变）：只有尺寸帧；什么都没变：一帧不发；`again`（回到这一页）时尺寸照发。
  assert.deepEqual(refitFrames(before, { ...before, size: { cols: 130, rows: 40 } }), ['{"cols":130,"rows":40}']);
  assert.deepEqual(refitFrames(before, before), []);
  assert.deepEqual(refitFrames(before, before, true), ['{"cols":120,"rows":40}']);
});
