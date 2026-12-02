// 「左栏跟随焦点」的判断（用户 2026-12-02）：聚焦的格子是什么，左栏就圈哪一行。
// 规则来源是 VS Code 资源管理器的 `explorer.autoReveal`（默认开：打开编辑器时选中对应文件
// 并滚进视野）。这里只测纯函数，组件接线的行为在 verify-crew 里走真实路径。

import assert from "node:assert/strict";
import { test } from "node:test";

import type { InstanceGroup } from "../api/types.ts";
import { focusRow, revealKeys, rowKey, rowSelector } from "./focusRow.ts";

const group = (parent: string | null, children: InstanceGroup["children"]): InstanceGroup => ({
  parent:
    parent === null
      ? null
      : { address: parent, name: "commander", agent: null, status: null, state: null, where: null, present: true },
  children,
});

const node = (address: string, children: InstanceGroup["children"] = []) => ({ address, children });

test("a staff page circles the staff row", () => {
  assert.deepEqual(focusRow({ kind: "staff", name: "fe-dev" }), { kind: "staff", name: "fe-dev" });
});

test("a terminal pane circles the row with that address", () => {
  assert.deepEqual(focusRow({ kind: "term", address: "t9", name: "shell-1" }), {
    kind: "term",
    address: "t9",
  });
});

test("flow, settings and an empty workspace circle nothing", () => {
  assert.equal(focusRow({ kind: "flow" }), null);
  assert.equal(focusRow({ kind: "settings", section: null }), null);
  assert.equal(focusRow(null), null);
});

test("rows are looked up by the attribute each list writes", () => {
  assert.equal(rowSelector({ kind: "staff", name: "fe-dev" }), '#staff .row[data-name="fe-dev"]');
  // 实例行、组头行与 shell 行都在 #aside 下，按地址找一行就够。
  assert.equal(rowSelector({ kind: "term", address: "t9" }), '#aside .row[data-address="t9"]');
});

test("a quote in a name cannot break out of the selector", () => {
  assert.equal(rowSelector({ kind: "staff", name: 'a"b' }), '#staff .row[data-name="a\\"b"]');
});

test("the row key follows the row kind", () => {
  assert.equal(rowKey({ kind: "staff", name: "fe-dev" }), "staff:fe-dev");
  assert.equal(rowKey({ kind: "term", address: "t9" }), "term:t9");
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
