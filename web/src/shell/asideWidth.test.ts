// 左栏宽度：夹取范围、cookie 往返、拖动条按键。

import assert from "node:assert/strict";
import { test } from "node:test";
import {
  ASIDE_DEFAULT,
  ASIDE_MIN,
  clampWidth,
  keyWidth,
  maxWidth,
  parseWidth,
  serializeWidth,
} from "./asideWidth.ts";

test("width is clamped between 180 px and half the viewport", () => {
  assert.equal(clampWidth(100, 1280), ASIDE_MIN);
  assert.equal(clampWidth(300.4, 1280), 300);
  assert.equal(clampWidth(900, 1280), 640);
  assert.equal(clampWidth(Number.NaN, 1280), ASIDE_DEFAULT);
});

test("a viewport narrower than twice the minimum still allows the minimum", () => {
  assert.equal(maxWidth(300), ASIDE_MIN);
  assert.equal(clampWidth(250, 300), ASIDE_MIN);
});

test("the cookie keeps only plain integers and drops the default", () => {
  assert.equal(parseWidth(null), ASIDE_DEFAULT);
  assert.equal(parseWidth("abc"), ASIDE_DEFAULT);
  assert.equal(parseWidth("-5"), ASIDE_DEFAULT);
  assert.equal(parseWidth("12.5"), ASIDE_DEFAULT);
  assert.equal(parseWidth("120"), ASIDE_MIN);
  assert.equal(parseWidth("420"), 420);
  assert.equal(serializeWidth(ASIDE_DEFAULT), null);
  assert.equal(serializeWidth(420), "420");
  assert.equal(parseWidth(serializeWidth(333)), 333);
});

test("arrow keys step by 16 px, 64 px with Shift, and stay in range", () => {
  assert.equal(keyWidth("ArrowRight", false, 280, 1280), 296);
  assert.equal(keyWidth("ArrowLeft", false, 280, 1280), 264);
  assert.equal(keyWidth("ArrowRight", true, 280, 1280), 344);
  assert.equal(keyWidth("ArrowLeft", true, 200, 1280), ASIDE_MIN);
  assert.equal(keyWidth("ArrowRight", false, 636, 1280), 640);
});

test("Home, End and Enter jump to the minimum, the maximum and the default", () => {
  assert.equal(keyWidth("Home", false, 400, 1280), ASIDE_MIN);
  assert.equal(keyWidth("End", false, 400, 1280), 640);
  assert.equal(keyWidth("Enter", false, 400, 1280), ASIDE_DEFAULT);
  assert.equal(keyWidth("Enter", false, 400, 400), 200);
  assert.equal(keyWidth("ArrowUp", false, 400, 1280), null);
  assert.equal(keyWidth("a", false, 400, 1280), null);
});
