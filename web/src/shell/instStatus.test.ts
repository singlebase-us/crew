// 状态图标映射：四个认得的 hc 状态、不认得的取值、取不到的值。

import assert from "node:assert/strict";
import { test } from "node:test";
import { statusIconOf } from "./instStatus.ts";

test("四个认得的 hc 状态各有一个字形、颜色和词条", () => {
  assert.deepEqual(statusIconOf("working"), { glyph: "●", cls: "w", label: "working" });
  assert.deepEqual(statusIconOf("idle"), { glyph: "◐", cls: "i", label: "idle" });
  assert.deepEqual(statusIconOf("blocked"), { glyph: "▲", cls: "b", label: "blocked" });
  assert.deepEqual(statusIconOf("done"), { glyph: "✓", cls: "d", label: "done" });
});

test("认不出的状态保留原值当提示，不冒充空闲", () => {
  assert.deepEqual(statusIconOf("starting"), { glyph: "·", cls: "i", label: "starting" });
});

test("status 和 state 都缺时说 Status unknown，而不是空提示", () => {
  for (const raw of [undefined, null, ""]) {
    assert.deepEqual(statusIconOf(raw), { glyph: "·", cls: "i", label: "Status unknown" });
  }
});
