// 覆盖式滚动条的几何：滑块长度 / 位置、拖动换算、点轨道翻页。

import assert from "node:assert/strict";
import { test } from "node:test";
import { dragScrollTop, pageStep, THUMB_MIN, thumbOf } from "./overlayScroll.ts";

test("no thumb when the content fits, even with a sub-pixel overflow", () => {
  assert.equal(thumbOf({ scrollTop: 0, scrollHeight: 400, clientHeight: 400 }, 400), null);
  assert.equal(thumbOf({ scrollTop: 0, scrollHeight: 400.6, clientHeight: 400 }, 400), null);
  assert.equal(thumbOf({ scrollTop: 0, scrollHeight: 800, clientHeight: 400 }, 0), null);
});

test("thumb length follows the visible share and its offset follows the scroll", () => {
  const box = { scrollHeight: 800, clientHeight: 400 };
  assert.deepEqual(thumbOf({ ...box, scrollTop: 0 }, 400), { size: 200, offset: 0 });
  assert.deepEqual(thumbOf({ ...box, scrollTop: 200 }, 400), { size: 200, offset: 100 });
  assert.deepEqual(thumbOf({ ...box, scrollTop: 400 }, 400), { size: 200, offset: 200 });
  // 越界的 scrollTop（弹性滚动、读数滞后）夹回轨道里。
  assert.deepEqual(thumbOf({ ...box, scrollTop: 900 }, 400), { size: 200, offset: 200 });
});

test("a very long list still gets a thumb of the minimum length", () => {
  const thumb = thumbOf({ scrollTop: 0, scrollHeight: 100_000, clientHeight: 400 }, 400);
  assert.deepEqual(thumb, { size: THUMB_MIN, offset: 0 });
});

test("dragging the thumb across its free track scrolls the whole range", () => {
  const box = { scrollTop: 0, scrollHeight: 800, clientHeight: 400 };
  assert.equal(dragScrollTop(box, 400, 0, 100), 200);
  assert.equal(dragScrollTop(box, 400, 0, 200), 400);
  assert.equal(dragScrollTop(box, 400, 0, 999), 400);
  assert.equal(dragScrollTop(box, 400, 300, -999), 0);
});

test("clicking the track above or below the thumb pages by most of the viewport", () => {
  const thumb = { size: 100, offset: 150 };
  assert.equal(pageStep(thumb, 20, 400), -350);
  assert.equal(pageStep(thumb, 260, 400), 350);
  assert.equal(pageStep(thumb, 200, 400), 0);
});
