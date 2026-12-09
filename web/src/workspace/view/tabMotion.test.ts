// 标签栏位置动画的计划：第一次记录不动、挪了的才滑、新来的浮上来、标签条宽度变了才补间。

import assert from "node:assert/strict";
import { test } from "node:test";
import { continuesStrip, planTabMotion, type StripSnapshot, translateXOf } from "./tabMotion.ts";

const snap = (tabs: Array<[string, number]>, width: number, content = width): StripSnapshot => ({ tabs: new Map(tabs), width, content });

test("the first snapshot plans no motion, so tabs do not all float in on page load", () => {
  assert.deepEqual(planTabMotion(null, snap([["a", 6], ["b", 120]], 240)), { slides: [], enters: [], strip: null });
});

test("tabs restored into an empty strip appear in place instead of growing out of it", () => {
  assert.deepEqual(planTabMotion(snap([], 12), snap([["a", 6], ["b", 120]], 240)), { slides: [], enters: [], strip: null });
});

test("closing a tab slides the tabs after it from their old places and shrinks the strip", () => {
  const before = snap([["a", 6], ["b", 120], ["c", 240]], 360);
  const after = snap([["a", 6], ["c", 120]], 240);
  assert.deepEqual(planTabMotion(before, after), { slides: [{ id: "c", dx: 120 }], enters: [], strip: { from: 360, to: 240 } });
});

test("a new tab enters and the strip grows, the tabs before it stay put", () => {
  const before = snap([["a", 6], ["b", 120]], 240);
  const after = snap([["a", 6], ["b", 120], ["n", 240]], 360);
  assert.deepEqual(planTabMotion(before, after), { slides: [], enters: ["n"], strip: { from: 240, to: 360 } });
});

test("reordering slides both swapped tabs by their offsets", () => {
  const before = snap([["a", 6], ["b", 120]], 240);
  const after = snap([["b", 6], ["a", 120]], 240);
  assert.deepEqual(planTabMotion(before, after), {
    slides: [
      { id: "b", dx: 114 },
      { id: "a", dx: -114 },
    ],
    enters: [],
    strip: null,
  });
});

test("switching the active tab without moving anything plans no motion", () => {
  const same = snap([["a", 6], ["b", 120.2]], 240.3);
  assert.deepEqual(planTabMotion(same, snap([["a", 6], ["b", 120]], 240)), { slides: [], enters: [], strip: null });
});

test("a strip that only got wider or narrower because the window or sidebar changed snaps without motion", () => {
  const before = snap([["a", 6], ["b", 120]], 400, 900);
  const after = snap([["a", 6], ["b", 120]], 700, 900);
  assert.deepEqual(planTabMotion(before, after), { slides: [], enters: [], strip: null });
});

test("renaming the last tab changes the content width, so the strip and the + button glide", () => {
  const before = snap([["a", 6], ["b", 120]], 240);
  const after = snap([["a", 6], ["b", 120]], 300);
  assert.deepEqual(planTabMotion(before, after).strip, { from: 240, to: 300 });
});

test("a re-render that keeps the strip's target width carries the running animation on instead of restarting it", () => {
  assert.equal(continuesStrip({ from: 837, to: 940 }, 940.2), true);
  assert.equal(continuesStrip({ from: 837, to: 940 }, 1044), false);
  assert.equal(continuesStrip(null, 940), false);
});

test("translateXOf reads the x offset of a computed matrix and treats anything else as zero", () => {
  assert.equal(translateXOf("matrix(1, 0, 0, 1, -42.5, 6)"), -42.5);
  assert.equal(translateXOf("none"), 0);
  assert.equal(translateXOf("matrix(1, 0, 0, 1)"), 0);
});
