// 覆盖式滚动条：滑块长度 / 位置、拖动换算、点轨道翻页，以及自动隐藏的出现状态与计时。

import assert from "node:assert/strict";
import { test } from "node:test";
import {
  dragScrollTop,
  pageStep,
  REVEAL_HOLD_MS,
  REVEAL_IDLE,
  revealHideDelay,
  revealOnDrag,
  revealOnHover,
  revealOnScroll,
  revealShown,
  THUMB_MIN,
  thumbOf,
} from "./overlayScroll.ts";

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

test("the bar stays hidden until something reveals it", () => {
  assert.equal(revealShown(REVEAL_IDLE, 10_000), false);
  // 指针不在左栏时，滚过之后停够 1 s 就藏回去。
  const scrolled = revealOnScroll(REVEAL_IDLE, 1000);
  assert.equal(revealShown(scrolled, 1500), true);
  assert.equal(revealShown(scrolled, 1999), true);
  assert.equal(revealShown(scrolled, 2000), false);
  assert.equal(revealShown(scrolled, 5000), false);
});

test("a fresh scroll extends the reveal", () => {
  const first = revealOnScroll(REVEAL_IDLE, 1000);
  const second = revealOnScroll(first, 1900);
  assert.equal(revealShown(second, 2800), true);
  assert.equal(revealShown(second, 2900), false);
});

test("hover and dragging pin the bar open, and leaving fades it after the hold", () => {
  assert.equal(revealShown(revealOnHover(REVEAL_IDLE, true), 999_999), true);
  assert.equal(revealShown(revealOnDrag(REVEAL_IDLE, true, 0), 999_999), true);
  // 松开滑块：按「刚滚过」算，指针还在左栏就继续显示，移出去再过 1 s 才藏。
  const released = revealOnDrag(revealOnHover(REVEAL_IDLE, true), false, 5000);
  assert.equal(revealShown(released, 5000), true);
  const left = revealOnHover(released, false);
  assert.equal(revealShown(left, 5999), true);
  assert.equal(revealShown(left, 6000), false);
});

test("the hide delay only schedules while the hold is running", () => {
  assert.equal(revealHideDelay(REVEAL_IDLE, 0), null);
  const scrolled = revealOnScroll(REVEAL_IDLE, 1000);
  assert.equal(revealHideDelay(scrolled, 1000), REVEAL_HOLD_MS);
  assert.equal(revealHideDelay(scrolled, 1600), 400);
  assert.equal(revealHideDelay(scrolled, 2000), null);
  // 悬停 / 拖动时不排计时：它们自己决定什么时候结束。
  assert.equal(revealHideDelay(revealOnHover(scrolled, true), 1000), null);
  assert.equal(revealHideDelay(revealOnDrag(scrolled, true, 1000), 1000), null);
});

test("a custom hold changes both the reveal window and the delay", () => {
  const scrolled = revealOnScroll(REVEAL_IDLE, 0);
  assert.equal(revealShown(scrolled, 400, 500), true);
  assert.equal(revealShown(scrolled, 500, 500), false);
  assert.equal(revealHideDelay(scrolled, 100, 500), 400);
});
