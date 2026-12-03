// 标签页点击部位：字形、名字、空白都激活；关闭与图钉各有自己的动作，不顺带激活。

import assert from "node:assert/strict";
import { test } from "node:test";
import { activatesSheet } from "./tabClick.ts";

test("clicking the glyph, the name or the tab's blank area activates the sheet", () => {
  assert.equal(activatesSheet("glyph"), true);
  assert.equal(activatesSheet("name"), true);
  assert.equal(activatesSheet("chrome"), true);
});

test("clicking the close button or the pin does not activate the sheet", () => {
  assert.equal(activatesSheet("close"), false);
  assert.equal(activatesSheet("pin"), false);
});
