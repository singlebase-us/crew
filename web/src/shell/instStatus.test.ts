// 状态图标映射：四个认得的 hc 状态、不认得的取值、取不到的值，以及「启动中」。

import assert from "node:assert/strict";
import { test } from "node:test";
import { descendantStatuses, statusIconFor, statusIconOf, statusIconWithReports, type StatusIcon } from "./instStatus.ts";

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
  assert.deepEqual(statusIconWithReports(statusIconOf("error"), ["working"]), {
    name: "blocked",
    cls: "b",
    label: "error",
  });
});

test("认不出的状态保留原值当提示，不冒充空闲", () => {
  assert.deepEqual(statusIconOf("starting"), { name: "unknown", cls: "i", label: "starting" });
});

test("status 和 state 都缺时说 Status unknown，而不是空提示", () => {
  for (const raw of [undefined, null, ""]) {
    assert.deepEqual(statusIconOf(raw), { name: "unknown", cls: "i", label: "Status unknown" });
  }
});

const REPORTS_WORKING: StatusIcon = { name: "working", cls: "w", label: "working (reports are working)" };
const STARTING: StatusIcon = { name: "starting", cls: "s", label: "Starting" };

test("crew 实例终端还活着、hc 还没认出 agent、也没给状态时是启动中", () => {
  for (const status of [null, undefined, ""]) {
    for (const agent of [null, undefined, "", "zsh", "powershell.exe"]) {
      assert.deepEqual(statusIconFor(status, "live", true, agent), STARTING);
    }
  }
});

test("hc 认出来之后以 hc 为准，不再显示启动中", () => {
  assert.deepEqual(statusIconFor("idle", "live", true, "zsh"), statusIconOf("idle"));
  assert.deepEqual(statusIconFor("working", "live", true, "claude-code"), statusIconOf("working"));
});

test("hc 认出了 agent 却没给状态，照实画问号，不一直说启动中", () => {
  // 评审 P2：agent 永远不发状态（ADR 第 8 条那种）的终端不能卡在启动中。
  for (const agent of ["pi", "claude", "claude-code", "codex"]) {
    assert.deepEqual(statusIconFor(null, "live", true, agent), statusIconOf("live"));
  }
});

test("不是 crew 实例或终端已不在时，没状态仍是问号", () => {
  assert.deepEqual(statusIconFor(null, "live", false, "zsh"), statusIconOf("live"));
  assert.deepEqual(statusIconFor(null, "finished", true, "zsh"), statusIconOf("finished"));
  assert.deepEqual(statusIconFor(null, null, true, "zsh"), statusIconOf(null));
  assert.deepEqual(statusIconFor(null, null, false, "zsh"), statusIconOf(null));
});

test("启动中不被下级 working 盖成工作中（它不是在干活）", () => {
  assert.deepEqual(statusIconWithReports(STARTING, ["working"]), STARTING);
  assert.deepEqual(statusIconWithReports(STARTING, ["done", "working"]), STARTING);
});

test("下级在工作时，已完成的上级显示工作中并说明是下级在工作", () => {
  assert.deepEqual(statusIconWithReports(statusIconOf("done"), ["done", "working"]), REPORTS_WORKING);
  assert.deepEqual(statusIconWithReports(statusIconOf("idle"), ["working"]), REPORTS_WORKING);
  assert.deepEqual(statusIconWithReports(statusIconOf(undefined), ["working"]), REPORTS_WORKING);
});

test("孙辈在工作也算：后代按整棵子树收集", () => {
  const tree = [
    { address: "a", children: [{ address: "a1", children: [{ address: "a11", children: [] }] }] },
    { address: "b", children: [] },
  ];
  const status: Record<string, string> = { a: "done", a1: "idle", a11: "working", b: "done" };
  const all = descendantStatuses(tree, (address) => status[address]);
  assert.deepEqual(all, ["done", "idle", "working", "done"]);
  assert.deepEqual(statusIconWithReports(statusIconOf("done"), all), REPORTS_WORKING);
});

test("没有后代在工作时保持自身状态", () => {
  assert.deepEqual(
    statusIconWithReports(statusIconOf("done"), ["done", "idle", "blocked", undefined]),
    statusIconOf("done"),
  );
  assert.deepEqual(statusIconWithReports(statusIconOf("idle"), []), statusIconOf("idle"));
});

test("自身 working 或 blocked 时不被下级覆盖", () => {
  assert.deepEqual(statusIconWithReports(statusIconOf("working"), ["working"]), statusIconOf("working"));
  assert.deepEqual(statusIconWithReports(statusIconOf("blocked"), ["working"]), statusIconOf("blocked"));
});
