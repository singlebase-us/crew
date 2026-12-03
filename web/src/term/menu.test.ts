// 终端右键菜单的项：有选区才能复制，四项的顺序固定。

import assert from "node:assert/strict";
import { test } from "node:test";
import { type TermMenuActions, termMenuItems } from "./menu.ts";

function recorder(): { calls: string[]; actions: TermMenuActions } {
  const calls: string[] = [];
  return {
    calls,
    actions: {
      copy: () => calls.push("copy"),
      paste: () => calls.push("paste"),
      selectAll: () => calls.push("select-all"),
      clear: () => calls.push("clear"),
    },
  };
}

test("copy is disabled until the terminal has a selection", () => {
  const { actions } = recorder();
  const without = termMenuItems({ hasSelection: false }, actions);
  const withSelection = termMenuItems({ hasSelection: true }, actions);
  assert.deepEqual(
    without.map((item) => [item.id, item.disabled === true]),
    [
      ["copy", true],
      ["paste", false],
      ["select-all", false],
      ["clear", false],
    ],
  );
  assert.equal(withSelection[0]?.disabled, false);
});

test("the terminal menu offers copy, paste, select all and clear in order", () => {
  const { actions } = recorder();
  const items = termMenuItems({ hasSelection: true }, actions);
  assert.deepEqual(
    items.map((item) => [item.id, item.label, item.danger === true]),
    [
      ["copy", "Copy", false],
      ["paste", "Paste", false],
      ["select-all", "Select all", false],
      ["clear", "Clear screen", false],
    ],
  );
});

test("choosing an item runs the matching terminal action", () => {
  const { calls, actions } = recorder();
  for (const item of termMenuItems({ hasSelection: true }, actions)) item.onSelect();
  assert.deepEqual(calls, ["copy", "paste", "select-all", "clear"]);
});
