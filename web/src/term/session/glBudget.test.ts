// WebGL 预算：超了才交还，停放最久的先还，看得见的不还。

import assert from "node:assert/strict";
import { test } from "node:test";
import { GL_BUDGET, glToRelease } from "./glBudget.ts";

const holder = (item: string, visible: boolean, parkedAt = 0) => ({ item, visible, parkedAt });

test("parked terminals keep WebGL while the total is within the budget", () => {
  assert.deepEqual(glToRelease([holder("a", true), holder("b", false, 5), holder("c", false, 9)], 3), []);
});

test("over the budget, the terminal parked longest gives WebGL back first", () => {
  const holders = [holder("a", true), holder("late", false, 30), holder("early", false, 10), holder("mid", false, 20)];
  assert.deepEqual(glToRelease(holders, 2), ["early", "mid"]);
});

test("visible terminals never give WebGL back, even over the budget", () => {
  assert.deepEqual(glToRelease([holder("a", true), holder("b", true), holder("c", false, 1)], 1), ["c"]);
});

test("the budget leaves half of Chromium's 16 contexts free", () => {
  assert.equal(GL_BUDGET, 8);
});
