import { test } from "node:test";
import assert from "node:assert/strict";

import { endingWith, endingWithParents, rowMenuItems, type RowActions } from "./rowActions.ts";

function recorder(): { ids: string[]; actions: RowActions } {
  const ids: string[] = [];
  return {
    ids,
    actions: {
      openProfile: (staff) => ids.push(`profile:${staff}`),
      end: (address) => ids.push(`stop:${address}`),
    },
  };
}

test("row_menu_items_offers_profile_then_stop", () => {
  const calls = recorder();
  const items = rowMenuItems({ staff: "alice", address: "t14m" }, calls.actions);
  assert.deepEqual(
    items.map((item) => [item.id, item.label, item.danger === true]),
    [
      ["profile", "Open profile", false],
      ["stop", "End terminal", true],
    ],
  );
  items[0]?.onSelect();
  items[1]?.onSelect();
  assert.deepEqual(calls.ids, ["profile:alice", "stop:t14m"]);
});

test("row_menu_items_keeps_only_stop_for_a_commander_terminal", () => {
  const calls = recorder();
  const items = rowMenuItems({ staff: null, address: "t12j" }, calls.actions);
  assert.deepEqual(
    items.map((item) => item.id),
    ["stop"],
  );
});

test("row_menu_items_is_empty_when_the_row_has_nothing_to_do", () => {
  const items = rowMenuItems({ staff: null, address: null }, recorder().actions);
  assert.equal(items.length, 0);
});

test("row_menu_items_still_opens_the_profile_of_a_gone_node", () => {
  const items = rowMenuItems({ staff: "alice", address: null }, recorder().actions);
  assert.deepEqual(
    items.map((item) => item.id),
    ["profile"],
  );
});

const tree = [
  {
    address: "root",
    children: [
      { address: "a", children: [{ address: "b", children: [] }] },
      { address: "c", children: [] },
    ],
  },
];

test("ending_with_takes_the_whole_subtree", () => {
  assert.deepEqual(endingWith("a", tree), ["a", "b"]);
  assert.deepEqual(endingWith("root", tree), ["root", "a", "b", "c"]);
  assert.deepEqual(endingWith("c", tree), ["c"]);
});

test("ending_with_of_an_unknown_address_is_itself", () => {
  assert.deepEqual(endingWith("t9z", tree), ["t9z"]);
});

test("ending_with_parents_walks_the_flat_table", () => {
  const nodes = [
    { address: "t12j", parent: null },
    { address: "t14m", parent: "t12j" },
    { address: "t15a", parent: "t14m" },
    { address: "t16b", parent: "t14m" },
    { address: "t17c", parent: "t12j" },
    { address: "t18d", parent: "t17c" },
  ];
  assert.deepEqual(endingWithParents("t14m", nodes), ["t14m", "t15a", "t16b"]);
  assert.deepEqual(endingWithParents("t15a", nodes), ["t15a"]);
  assert.deepEqual(endingWithParents("t12j", nodes), ["t12j", "t14m", "t17c", "t15a", "t16b", "t18d"]);
});

test("row_menu_items_offer_splits_before_stop_when_the_sidebar_asks", () => {
  const calls = recorder();
  const items = rowMenuItems(
    { staff: "alice", address: "t14m" },
    { ...calls.actions, split: (address, where) => calls.ids.push(`${where}:${address}`) },
  );
  assert.deepEqual(
    items.map((item) => item.id),
    ["profile", "split-right", "split-down", "stop"],
  );
  items[1]?.onSelect();
  items[2]?.onSelect();
  assert.deepEqual(calls.ids, ["right:t14m", "down:t14m"]);
  // 没有地址（已经不在的组头）就没有分屏项。
  assert.deepEqual(
    rowMenuItems({ staff: "alice", address: null }, { ...calls.actions, split: () => {} }).map((item) => item.id),
    ["profile"],
  );
});

test("row_menu_items_put_the_new_tab_before_the_splits_when_the_sidebar_asks", () => {
  const calls = recorder();
  const items = rowMenuItems(
    { staff: "alice", address: "t14m" },
    {
      ...calls.actions,
      openTab: (address) => calls.ids.push(`tab:${address}`),
      split: (address, where) => calls.ids.push(`${where}:${address}`),
    },
  );
  assert.deepEqual(
    items.map((item) => [item.id, item.label]),
    [
      ["profile", "Open profile"],
      ["open-tab", "Open in a new tab"],
      ["split-right", "Open to the right"],
      ["split-down", "Open below"],
      ["stop", "End terminal"],
    ],
  );
  items[1]?.onSelect();
  assert.deepEqual(calls.ids, ["tab:t14m"]);
  // 没有在线地址时没有「新标签页打开」。
  assert.deepEqual(
    rowMenuItems({ staff: null, address: null }, { ...calls.actions, openTab: () => {} }).map((item) => item.id),
    [],
  );
});

test("row_menu_items_offers_alias_before_stop_when_the_sidebar_asks", () => {
  const renamed: string[] = [];
  const items = rowMenuItems(
    { staff: null, address: "t14m" },
    {
      openProfile: () => {},
      end: () => {},
      rename: (address) => renamed.push(address),
    },
  );
  assert.deepEqual(
    items.map((item) => item.id),
    ["rename", "stop"],
  );
  items[0]?.onSelect();
  assert.deepEqual(renamed, ["t14m"]);
});

test("row menu offers Changes right after the profile for an instance with a worktree", () => {
  const calls = recorder();
  const items = rowMenuItems(
    { staff: "alice", address: "t14m" },
    { ...calls.actions, changes: (address) => calls.ids.push(`changes:${address}`) },
  );
  assert.deepEqual(
    items.map((item) => item.id),
    ["profile", "changes", "stop"],
  );
  items[1]?.onSelect();
  assert.deepEqual(calls.ids, ["changes:t14m"]);
  // 终端已经不在（没有地址）时没有这一项。
  assert.deepEqual(
    rowMenuItems({ staff: "alice", address: null }, { ...calls.actions, changes: () => {} }).map((item) => item.id),
    ["profile"],
  );
});
