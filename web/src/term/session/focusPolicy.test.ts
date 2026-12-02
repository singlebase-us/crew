// 终端抢不抢焦点（复审 2-2）：输入框在用时、键盘在左栏行上时都不抢，否则 xterm 里的 Tab 是 0x09，
// 焦点进去就出不来。

import assert from "node:assert/strict";
import { test } from "node:test";
import { mayTakeFocus } from "./focusPolicy.ts";

test("input in another control keeps the terminal from taking focus", () => {
  assert.equal(mayTakeFocus({ typingElsewhere: true, onSidebarRow: false }), false);
});

test("keyboard focus on a sidebar row keeps the terminal from taking focus", () => {
  assert.equal(mayTakeFocus({ typingElsewhere: false, onSidebarRow: true }), false);
});

test("nobody else is waiting for the keyboard, so the terminal takes focus", () => {
  assert.equal(mayTakeFocus({ typingElsewhere: false, onSidebarRow: false }), true);
});
