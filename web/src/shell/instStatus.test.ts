// 状态图标映射：四个认得的 hc 状态、不认得的取值、取不到的值，以及「启动中」。

import assert from "node:assert/strict";
import { test } from "node:test";
import claudeError from "./fixtures/hc-ls-claude-code-error.json" with { type: "json" };
import piError from "./fixtures/hc-ls-error.json" with { type: "json" };
import {
  descendantStatuses,
  iconsWithReports,
  instanceIcons,
  statusIconFor,
  statusIconOf,
  statusIconWithReports,
  type StatusIcon,
} from "./instStatus.ts";

test("四个认得的 hc 状态各有一个图标名、颜色和词条", () => {
  assert.deepEqual(statusIconOf("working"), { name: "working", cls: "w", label: "working" });
  assert.deepEqual(statusIconOf("idle"), { name: "idle", cls: "i", label: "idle" });
  assert.deepEqual(statusIconOf("blocked"), { name: "blocked", cls: "b", label: "blocked" });
  assert.deepEqual(statusIconOf("done"), { name: "done", cls: "d", label: "done" });
});

test("hc 报 error（API 出错、网络中断）时画受阻的三角形，提示写 error", () => {
  assert.deepEqual(statusIconOf("error"), { name: "blocked", cls: "b", label: "error" });
});

test("instanceIcons draws a real hc error sample as the blocked triangle", () => {
  for (const sample of [piError, claudeError]) {
    const icons = instanceIcons({ ...sample, tree: [] }, () => false, new Map());
    for (const terminal of sample.terminals) {
      assert.deepEqual(icons.get(terminal.address), { name: "blocked", cls: "b", label: "error" }, terminal.agent);
    }
  }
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

const WAITING: StatusIcon = { name: "waiting", cls: "w", label: "waiting" };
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

test("启动中不被下级 working 盖成等待中（它还没认出来）", () => {
  assert.deepEqual(statusIconWithReports(STARTING, ["working"]), STARTING);
  assert.deepEqual(statusIconWithReports(STARTING, ["done", "working"]), STARTING);
});

test("a done or idle lead whose reports work shows waiting, the same glyph and word as the team flow", () => {
  assert.deepEqual(statusIconWithReports(statusIconOf("done"), ["done", "working"]), WAITING);
  assert.deepEqual(statusIconWithReports(statusIconOf("idle"), ["working"]), WAITING);
  assert.deepEqual(statusIconWithReports(statusIconOf(undefined), ["working"]), WAITING);
});

test("孙辈在工作也算：后代按整棵子树收集", () => {
  const tree = [
    { address: "a", children: [{ address: "a1", children: [{ address: "a11", children: [] }] }] },
    { address: "b", children: [] },
  ];
  const status: Record<string, string> = { a: "done", a1: "idle", a11: "working", b: "done" };
  const all = descendantStatuses(tree, (address) => status[address]);
  assert.deepEqual(all, ["done", "idle", "working", "done"]);
  assert.deepEqual(statusIconWithReports(statusIconOf("done"), all), WAITING);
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

test("the pane title bar gets waiting for leads and middle nodes whose reports work", () => {
  // 组头 r（自己 done）← a（自己 idle）← a1（working）；b 是没有孩子的叶子，原样。
  const own = new Map<string, StatusIcon>([
    ["r", statusIconOf("done")],
    ["a", statusIconOf("idle")],
    ["a1", statusIconOf("working")],
    ["b", statusIconOf("done")],
  ]);
  const children = [{ address: "a", children: [{ address: "a1", children: [] }] }, { address: "b", children: [] }];
  const groups = [{ parent: { address: "r" }, children }];
  const raw: Record<string, string> = { r: "done", a: "idle", a1: "working", b: "done" };
  const out = iconsWithReports(own, groups, (address) => raw[address]);
  assert.deepEqual(out.get("r"), WAITING);
  assert.deepEqual(out.get("a"), WAITING);
  assert.deepEqual(out.get("a1"), statusIconOf("working"));
  assert.deepEqual(out.get("b"), statusIconOf("done"));
  // 没有组头的一组（父终端不在）里有孩子的节点也套。
  const loose = iconsWithReports(own, [{ parent: null, children }], (address) => raw[address]);
  assert.deepEqual(loose.get("a"), WAITING);
  assert.deepEqual(loose.get("r"), statusIconOf("done"));
});

test("the sidebar rows and the pane title bar read one instanceIcons over /api/instances", () => {
  // 评审 P2-2：App（面板标题栏）与 Instances（左栏的行）都调这一个函数。组头 R 自己是未看的完成（turn 2 > 1）、
  // 下级 a 空闲、孙辈 a1 在 working；b 是未看的完成；s 刚派出去还没认出来；另一组的组头 x 不是员工、也没状态。
  const terminals = [
    { address: "a", status: "idle", state: "live", agent: "pi", turn: 1, seen_turn: 1 },
    { address: "a1", status: "working", state: "live", agent: "pi" },
    { address: "b", status: "idle", state: "live", agent: "pi", turn: 3, seen_turn: 2 },
    { address: "s", status: null, state: "live", agent: "zsh" },
  ];
  type Parent = { address: string; status: string | null; state: string; agent: string; turn?: number; seen_turn?: number; staff: string | null };
  const tree: { parent: Parent | null; children: { address: string; children: { address: string; children: never[] }[] }[] }[] = [
    {
      parent: { address: "R", status: "idle", state: "live", agent: "pi", turn: 2, seen_turn: 1, staff: "commander" },
      children: [
        { address: "a", children: [{ address: "a1", children: [] }] },
        { address: "b", children: [] },
        { address: "s", children: [] },
      ],
    },
    { parent: { address: "x", status: null, state: "live", agent: "zsh", staff: null }, children: [] },
  ];
  const crew = (parent: Parent) => parent.staff !== null;
  const icons = instanceIcons({ terminals, tree }, crew, new Map());
  assert.deepEqual(icons.get("R"), WAITING);
  assert.deepEqual(icons.get("a"), WAITING);
  assert.deepEqual(icons.get("a1"), statusIconOf("working"));
  assert.deepEqual(icons.get("b"), statusIconOf("done"));
  assert.deepEqual(icons.get("s"), STARTING);
  assert.deepEqual(icons.get("x"), statusIconOf("live"));
  // 本页刚把 b 标成看过：b 变空闲，其余不变。
  assert.deepEqual(instanceIcons({ terminals, tree }, crew, new Map([["b", 3]])).get("b"), statusIconOf("idle"));
  assert.equal(instanceIcons(null, crew, new Map()).size, 0);
});
