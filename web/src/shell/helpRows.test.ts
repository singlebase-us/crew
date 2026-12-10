// 帮助弹层的行：键位来自有效键表（macOS 显示 Cmd）、解绑的命令不列、三组分屏键合成一行的条件。

import assert from "node:assert/strict";
import { test } from "node:test";
import { buildKeymap, defaultKeymap } from "../keymap/resolve.ts";
import { helpRows, type HelpRow } from "./helpRows.ts";

const CLIPBOARD = { copy: "Ctrl+Shift+C", paste: "Ctrl+Shift+V" };

function byId(rows: readonly HelpRow[]): Map<string, HelpRow> {
  return new Map(rows.map((row) => [row.id, row]));
}

test("help lists the effective keys and leaves out unbound commands", () => {
  const linux = helpRows(defaultKeymap("linux"), CLIPBOARD);
  // 默认行的顺序与键位。
  assert.deepEqual(
    linux.map((row) => [row.keys.join(" / "), row.label]),
    [
      ["Ctrl+Shift+C", "Copy the selection in the terminal"],
      ["Ctrl+Shift+V", "Paste into the terminal"],
      ["Ctrl+Shift+T", "New tab with a shell"],
      ["Ctrl+Shift+G", "Open the team flow"],
      ["Ctrl+Shift+B", "Toggle the sidebar"],
      ["Ctrl+Alt+B", "Toggle the right sidebar"],
      ["Ctrl+Tab", "Next tab"],
      ["Ctrl+Shift+Tab", "Previous tab"],
      ["Ctrl+Shift+W", "Close the tab (a pinned tab stays; a tab with a staff member keeps its shells)"],
      ["Ctrl+\\", "Split the focused pane to the right"],
      ["Ctrl+K Ctrl+\\", "Split the focused pane downward (the second key works with or without the modifier)"],
      ["Ctrl+1…8", "Focus the first … eighth pane"],
      ["Ctrl+K Ctrl+←/→/↑/↓", "Focus the pane to the left, right, above, or below (the second key works with or without the modifier)"],
      ["Ctrl+Alt+←/→/↑/↓", "Move the focused pane there (swaps with its neighbour)"],
      ["Alt+←/→", "Move a tab left or right"],
      ["Shift+F10 / Menu", "Menu for a tab or a pane"],
      ["/", "Focus the search box"],
      ["?", "Show this help"],
      ["Ctrl+S", "Save the profile being edited"],
      ["Esc", "Close a dialog / leave the search box"],
    ],
  );
  // macOS 显示 Cmd（改之前写死 Ctrl）；Ctrl+Tab 两个平台都是 Ctrl。
  const mac = byId(helpRows(defaultKeymap("mac"), { copy: "Cmd+C", paste: "Cmd+V" }));
  assert.deepEqual(mac.get("new_shell_tab")?.keys, ["Cmd+Shift+T"]);
  assert.deepEqual(mac.get("toggle_sidebar")?.keys, ["Cmd+Shift+B"]);
  assert.deepEqual(mac.get("split_down")?.keys, ["Cmd+K Cmd+\\"]);
  assert.deepEqual(mac.get("next_tab")?.keys, ["Ctrl+Tab"]);
  assert.deepEqual(mac.get("save")?.keys, ["Cmd+S", "Ctrl+S"]);
  assert.deepEqual(mac.get("move_pane_left,move_pane_right,move_pane_up,move_pane_down")?.keys, ["Cmd+Option+←/→/↑/↓"]);
  // 解绑的不列；改过的照新键列。
  const custom = byId(helpRows(buildKeymap("linux", { split_right: [], new_shell_tab: ["mod+t"], toggle_sidebar: ["mod+shift+y"] }), CLIPBOARD));
  assert.equal(custom.has("split_right"), false);
  assert.deepEqual(custom.get("new_shell_tab")?.keys, ["Ctrl+T"]);
  assert.deepEqual(custom.get("toggle_sidebar")?.keys, ["Ctrl+Shift+Y"]);
});

test("help groups the pane keys into one row while they keep the pattern", () => {
  // 改了其中一条：不再符合规律，逐条列（说明用命令表的那句，带 n）。
  const broken = helpRows(buildKeymap("linux", { focus_pane_3: ["mod+alt+3"] }), CLIPBOARD);
  const panes = broken.filter((row) => row.id.startsWith("focus_pane_"));
  assert.equal(panes.length, 8);
  assert.deepEqual(panes[2], { id: "focus_pane_3", keys: ["Ctrl+Alt+3"], label: "Focus pane {n}", n: 3 });
  // 一条有两个键、或解绑了一条：也逐条列，解绑的那条不列。
  const twoKeys = helpRows(buildKeymap("linux", { focus_left: ["mod+k mod+left", "mod+k h"] }), CLIPBOARD);
  assert.equal(twoKeys.filter((row) => row.id.startsWith("focus_") && !row.id.startsWith("focus_pane")).length, 5);
  const unbound = helpRows(buildKeymap("linux", { move_pane_up: [] }), CLIPBOARD);
  assert.deepEqual(
    unbound.filter((row) => row.id.startsWith("move_pane")).map((row) => row.id),
    ["move_pane_left", "move_pane_right", "move_pane_down"],
  );
  // 整组都换了前缀但仍只差最后一个键名：照样合成一行。
  const moved = byId(
    helpRows(buildKeymap("linux", { focus_left: ["mod+j left"], focus_right: ["mod+j right"], focus_up: ["mod+j up"], focus_down: ["mod+j down"] }), CLIPBOARD),
  );
  assert.deepEqual(moved.get("focus_left,focus_right,focus_up,focus_down")?.keys, ["Ctrl+J ←/→/↑/↓"]);
});
