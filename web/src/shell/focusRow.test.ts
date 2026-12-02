// 「左栏跟随焦点」的判断（用户 2026-12-02）：聚焦的格子是什么，左栏就圈哪一行。
// 规则来源是 VS Code 资源管理器的 `explorer.autoReveal`（默认开：打开编辑器时选中对应文件
// 并滚进视野）。这里只测纯函数，组件接线的行为在 verify-crew 里走真实路径。

import assert from "node:assert/strict";
import { test } from "node:test";

import type { InstanceGroup, Instances } from "../api/types.ts";
import {
  focusRow,
  revealKeys,
  rowKey,
  rowSelector,
  sidebarFocusAfterChange,
  sidebarRows,
  type SidebarRows,
  termPlace,
} from "./focusRow.ts";
import type { Content } from "../workspace/model/sheets.ts";

const group = (parent: string | null, children: InstanceGroup["children"]): InstanceGroup => ({
  parent:
    parent === null
      ? null
      : { address: parent, name: "commander", agent: null, status: null, state: null, where: null, present: true },
  children,
});

const node = (address: string, children: InstanceGroup["children"] = []) => ({ address, children });

/** 接口返回的实例列表：树与平铺列表都给，`sidebarRows` 自己按 `tree` 有没有选。 */
const instancesOf = (tree: InstanceGroup[], terminals: string[] = []): Instances => ({
  terminals: terminals.map((address) => ({ address })),
  tree,
});

/** 只按名字 / 地址找行时用：空的行分布。 */
const noRows: SidebarRows = { instances: new Set(), groups: new Set(), shells: new Set() };

const term = (address: string): Content => ({ kind: "term", address, name: null });

test("a staff page circles the staff row", () => {
  assert.deepEqual(focusRow({ kind: "staff", name: "fe-dev" }, noRows), { kind: "staff", name: "fe-dev" });
});

test("a terminal pane circles the row with that address", () => {
  const rows = sidebarRows(instancesOf([group(null, [node("t9")])], ["t9"]), new Set());
  assert.deepEqual(focusRow(term("t9"), rows), { kind: "term", address: "t9", place: "instance" });
});

test("flow, settings and an empty workspace circle nothing", () => {
  assert.equal(focusRow({ kind: "flow" }, noRows), null);
  assert.equal(focusRow({ kind: "settings", section: null }, noRows), null);
  assert.equal(focusRow(null, noRows), null);
});

test("the same terminal in the instance tree and the shell list circles only the instance row", () => {
  const rows = sidebarRows(instancesOf([group(null, [node("t9")])], ["t9"]), new Set(["t9"]));
  assert.equal(termPlace("t9", rows), "instance");
  assert.deepEqual(focusRow(term("t9"), rows), { kind: "term", address: "t9", place: "instance" });
});

test("a parent shell that is also listed under shells circles only the group header", () => {
  const rows = sidebarRows(instancesOf([group("t1", [node("t2")])], ["t1"]), new Set(["t1"]));
  assert.equal(termPlace("t1", rows), "group");
  assert.deepEqual(focusRow(term("t1"), rows), { kind: "term", address: "t1", place: "group" });
});

test("a page shell circles its shell row", () => {
  const rows = sidebarRows(instancesOf([group("t1", [node("t2")])]), new Set(["t8"]));
  assert.equal(termPlace("t8", rows), "shell");
  assert.deepEqual(focusRow(term("t8"), rows), { kind: "term", address: "t8", place: "shell" });
});

test("a terminal the sidebar does not list circles nothing", () => {
  const rows = sidebarRows(instancesOf([group("t1", [node("t2")])]), new Set());
  assert.equal(termPlace("t9", rows), null);
  assert.equal(focusRow(term("t9"), rows), null);
});

test("without a tree the flat terminal list is the instance rows", () => {
  const rows = sidebarRows(instancesOf([], ["t1", "t2"]), new Set(["t8"]));
  assert.deepEqual([...rows.instances].sort(), ["t1", "t2"]);
  assert.deepEqual([...rows.groups], []);
  assert.equal(termPlace("t8", rows), "shell");
});

test("with a tree only its nodes are instance rows, never a claimed parent", () => {
  const rows = sidebarRows(instancesOf([group("t1", [node("t2")])], ["t1", "t2"]), new Set());
  assert.deepEqual([...rows.instances], ["t2"]);
  assert.deepEqual([...rows.groups], ["t1"]);
});

test("rows are looked up by the attribute each list writes", () => {
  assert.equal(rowSelector({ kind: "staff", name: "fe-dev" }), '#staff .row[data-name="fe-dev"]');
  // 终端行限定到它所在的节：同一地址既是组头又是 Shell 行时，键盘焦点要落在被圈住的那一行。
  assert.equal(rowSelector({ kind: "term", address: "t9", place: "instance" }), '#instances .row.inst[data-address="t9"]');
  assert.equal(rowSelector({ kind: "term", address: "t9", place: "group" }), '#instances .row.grp[data-address="t9"]');
  assert.equal(rowSelector({ kind: "term", address: "t9", place: "shell" }), '#shells .row[data-address="t9"]');
});

// 复审 2-1 / 2-2：指针换内容 → 焦点进内容；键盘换内容 → 焦点留在那一行；按下时焦点不在行上 → 不动。
// `focusWasInRow` 是按下那一刻的快照（新挂载的终端格会先抢焦点，换完再看就晚了）。
test("a pointer change moves focus into the content, away from the sidebar row", () => {
  assert.equal(
    sidebarFocusAfterChange({ pointer: true, focusWasInRow: true, hasRow: true, openedContent: false }),
    "content",
  );
});

test("a keyboard change keeps focus on the matching row so Tab can move on", () => {
  assert.equal(
    sidebarFocusAfterChange({ pointer: false, focusWasInRow: true, hasRow: true, openedContent: false }),
    "row",
  );
});

test("a change while the search box has focus never steals it", () => {
  // 搜索框在 #aside 里但不是 `.row`：终端退出这类非用户操作换内容时不能把焦点搬走。
  assert.equal(
    sidebarFocusAfterChange({ pointer: false, focusWasInRow: false, hasRow: true, openedContent: false }),
    null,
  );
  assert.equal(
    sidebarFocusAfterChange({ pointer: true, focusWasInRow: false, hasRow: true, openedContent: false }),
    null,
  );
});

test("a keyboard change with no matching row leaves focus where it is", () => {
  // 协作图、设置没有对应的行：不把焦点送进内容（那会变成键盘陷阱）。
  assert.equal(
    sidebarFocusAfterChange({ pointer: false, focusWasInRow: true, hasRow: false, openedContent: false }),
    null,
  );
});

// 复审 P2（2026-12-03）：Ctrl+Shift+T 在左栏行上按，新 shell 却拿不到焦点（焦点被放回那一行）。
// 新开的内容是用户点名要的，照 VS Code 直接进内容——它和「切到已有内容」不是一回事。
test("a freshly opened shell takes focus even when the shortcut was pressed on a sidebar row", () => {
  assert.equal(
    sidebarFocusAfterChange({ pointer: false, focusWasInRow: true, hasRow: true, openedContent: true }),
    "content",
  );
});

test("a shell opened from the + button takes focus too, not back to the button", () => {
  // 「+」在标签栏里，按下时焦点不在左栏行上：旧分支在这里返回 null，焦点留在按钮上。
  assert.equal(
    sidebarFocusAfterChange({ pointer: true, focusWasInRow: false, hasRow: false, openedContent: true }),
    "content",
  );
});

test("a quote in a name cannot break out of the selector", () => {
  assert.equal(rowSelector({ kind: "staff", name: 'a"b' }), '#staff .row[data-name="a\\"b"]');
});

test("the row key follows the row kind", () => {
  assert.equal(rowKey({ kind: "staff", name: "fe-dev" }), "staff:fe-dev");
  assert.equal(rowKey({ kind: "term", address: "t9", place: "instance" }), "term:instance:t9");
  assert.equal(rowKey({ kind: "term", address: "t9", place: "shell" }), "term:shell:t9");
  assert.equal(rowKey(null), null);
});

test("a terminal nested in a group needs its section and parents expanded", () => {
  const tree = [group("t1", [node("t2", [node("t3")]), node("t4")])];
  assert.deepEqual(revealKeys(tree, "t3", new Set()), ["sec", "g:t1", "n:t2"]);
  assert.deepEqual(revealKeys(tree, "t4", new Set()), ["sec", "g:t1"]);
});

test("a group header only needs its section expanded", () => {
  const tree = [group("t1", [node("t2")])];
  assert.deepEqual(revealKeys(tree, "t1", new Set()), ["sec"]);
});

test("a single tree without a parent renders its nodes under the section", () => {
  const tree = [group(null, [node("t2", [node("t3")])])];
  assert.deepEqual(revealKeys(tree, "t3", new Set()), ["sec", "n:t2"]);
});

test("a web shell lives in its own section", () => {
  const tree = [group("t1", [node("t2")])];
  assert.deepEqual(revealKeys(tree, "t8", new Set(["t8"])) , ["shells"]);});

test("an address the sidebar does not list needs nothing expanded", () => {
  assert.deepEqual(revealKeys([group("t1", [node("t2")])], "t9", new Set()), []);
});
