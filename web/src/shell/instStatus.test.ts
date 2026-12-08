// 状态图标映射：四个认得的 hc 状态、不认得的取值、取不到的值。

import assert from "node:assert/strict";
import { test } from "node:test";
import { descendantStatuses, statusIconOf, statusIconWithReports } from "./instStatus.ts";

test("四个认得的 hc 状态各有一个图标名、颜色和词条", () => {
  assert.deepEqual(statusIconOf("working"), { name: "working", cls: "w", label: "working" });
  assert.deepEqual(statusIconOf("idle"), { name: "idle", cls: "i", label: "idle" });
  assert.deepEqual(statusIconOf("blocked"), { name: "blocked", cls: "b", label: "blocked" });
  assert.deepEqual(statusIconOf("done"), { name: "done", cls: "d", label: "done" });
});

test("hc 报 error（API 出错、网络中断）时画受阻的三角形，提示写 error", () => {
  assert.deepEqual(statusIconOf("error"), { name: "blocked", cls: "b", label: "error" });
});

test("自身 error 时不被下级 working 盖掉", () => {
  assert.deepEqual(statusIconWithReports("error", ["working"]), { name: "blocked", cls: "b", label: "error" });
});

test("认不出的状态保留原值当提示，不冒充空闲", () => {
  assert.deepEqual(statusIconOf("starting"), { name: "unknown", cls: "i", label: "starting" });
});

test("status 和 state 都缺时说 Status unknown，而不是空提示", () => {
  for (const raw of [undefined, null, ""]) {
    assert.deepEqual(statusIconOf(raw), { name: "unknown", cls: "i", label: "Status unknown" });
  }
});

const REPORTS_WORKING = { name: "working", cls: "w", label: "working (reports are working)" };

test("下级在工作时，已完成的上级显示工作中并说明是下级在工作", () => {
  assert.deepEqual(statusIconWithReports("done", ["done", "working"]), REPORTS_WORKING);
  assert.deepEqual(statusIconWithReports("idle", ["working"]), REPORTS_WORKING);
  assert.deepEqual(statusIconWithReports(undefined, ["working"]), REPORTS_WORKING);
});

test("孙辈在工作也算：后代按整棵子树收集", () => {
  const tree = [
    { address: "a", children: [{ address: "a1", children: [{ address: "a11", children: [] }] }] },
    { address: "b", children: [] },
  ];
  const status: Record<string, string> = { a: "done", a1: "idle", a11: "working", b: "done" };
  const all = descendantStatuses(tree, (address) => status[address]);
  assert.deepEqual(all, ["done", "idle", "working", "done"]);
  assert.deepEqual(statusIconWithReports("done", all), REPORTS_WORKING);
});

test("没有后代在工作时保持自身状态", () => {
  assert.deepEqual(statusIconWithReports("done", ["done", "idle", "blocked", undefined]), statusIconOf("done"));
  assert.deepEqual(statusIconWithReports("idle", []), statusIconOf("idle"));
});

test("自身 working 或 blocked 时不被下级覆盖", () => {
  assert.deepEqual(statusIconWithReports("working", ["working"]), statusIconOf("working"));
  assert.deepEqual(statusIconWithReports("blocked", ["working"]), statusIconOf("blocked"));
});
