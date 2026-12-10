// workTime.ts 的单元测试（PLAN §4.38.6）。

import assert from "node:assert/strict";
import { test } from "node:test";
import { formatDuration, nodeWork, toLocalWork, workShown, type Work } from "./workTime.ts";
import { buildFlow } from "./model.ts";
import { instanceIcons } from "../shell/instStatus.ts";
import type { FlowGraphNode, FlowGraphReply } from "../api/types";

const T0 = 1_796_805_521_127;

const running = (workedMs: number, sinceMs: number): Work => ({ workedMs, sinceMs });
const stopped = (workedMs: number): Work => ({ workedMs, sinceMs: null });

function graphNode(over: Partial<FlowGraphNode>): FlowGraphNode {
  return {
    address: "t1", kind: "staff", parent: null, present: true, cycle: false, name: "senior-be-x", alias: null,
    where: null, agent: "claude", state: "live", status: "idle", staff: "senior-be", title: null, model: null,
    reports_to: null, report_source: null, doing: null, ...over,
  };
}

function reply(nodes: FlowGraphNode[], generated_ms = T0): FlowGraphReply {
  return { generated_ms, nodes, others: [] };
}

test("a working node counts up from worked plus since", () => {
  const work = running(42_000, T0);
  assert.deepEqual(workShown("working", work, T0), { kind: "live", ms: 42_000 });
  assert.deepEqual(workShown("working", work, T0 + 5_500), { kind: "live", ms: 47_500 });
});

test("a blocked node shows the time before the block as paused", () => {
  assert.deepEqual(workShown("blocked", stopped(54_000), T0 + 99_000), { kind: "paused", ms: 54_000 });
});

test("a done or error node shows the total", () => {
  assert.deepEqual(workShown("done", stopped(192_000), T0), { kind: "ended", ms: 192_000 });
  assert.deepEqual(workShown("error", stopped(3_000), T0), { kind: "ended", ms: 3_000 });
});

test("an idle node shows nothing", () => {
  assert.equal(workShown("idle", stopped(192_000), T0), null);
  assert.equal(workShown(null, stopped(192_000), T0), null);
});

test("a node without work shows nothing", () => {
  assert.equal(workShown("working", null, T0), null);
  assert.equal(workShown("done", null, T0), null);
  // 状态与记录对不上（working 却没有进行中的段，或反过来）：宁可不显示。
  assert.equal(workShown("working", stopped(1_000), T0), null);
  assert.equal(workShown("done", running(1_000, T0), T0), null);
});

test("a commander lit only by working reports shows no time", () => {
  // Commander 自己是完成（未看，turn 2 > 已读 1）、带着上一次工作的时长，下级在 working：节点显示「等待中」，
  // 时长不显示（用户 2026-12-09：等待不计时）；下级照常走秒。
  const flow = buildFlow(
    reply([
      graphNode({ address: "t0", kind: "root", status: "idle", turn: 2, seen_turn: 1, work: { worked_ms: 60_000, since_ms: null } }),
      graphNode({ address: "t1", parent: "t0", reports_to: "t0", status: "working", work: { worked_ms: 0, since_ms: T0 - 3_000 } }),
    ]),
  );
  const [commander, report] = flow.nodes;
  assert.ok(commander !== undefined && report !== undefined);
  assert.equal(commander.lit, true);
  assert.equal(commander.shown, "done");
  assert.equal(commander.waiting, true);
  // 不经等待门时它本会显示 1 分钟：门是 `nodeWork` 加的。
  assert.deepEqual(workShown(commander.shown, commander.work, T0), { kind: "ended", ms: 60_000 });
  assert.equal(nodeWork(commander, T0), null);
  assert.deepEqual(nodeWork(report, T0), { kind: "live", ms: 3_000 });
});

test("clock skew from generated_ms is corrected and never negative", () => {
  // serve 的钟比本机快 800 ms：本机收到回复时是 T0 - 800。
  const flow = buildFlow(reply([graphNode({ status: "working", work: { worked_ms: 0, since_ms: T0 - 2_000 } })]), new Map(), T0 - 800);
  const node = flow.nodes[0];
  assert.ok(node !== undefined);
  assert.deepEqual(node.work, { workedMs: 0, sinceMs: T0 - 2_800 });
  assert.deepEqual(workShown("working", node.work, T0 - 800), { kind: "live", ms: 2_000 });
  // 本机的钟落在段起点之前（刚开始工作、钟又有偏差）：当前段按 0 算，不显示负数。
  assert.deepEqual(workShown("working", running(5_000, T0), T0 - 300), { kind: "live", ms: 5_000 });
  assert.equal(toLocalWork(undefined, 0), null);
  assert.equal(buildFlow(reply([graphNode({})])).nodes[0]?.work, null);
});

test("durations are formatted by size", () => {
  assert.deepEqual(formatDuration(0), { msg: "{s}s", params: { s: 0 } });
  assert.deepEqual(formatDuration(45_999), { msg: "{s}s", params: { s: 45 } });
  assert.deepEqual(formatDuration(192_000), { msg: "{m}m {s}s", params: { m: 3, s: "12" } });
  assert.deepEqual(formatDuration(65_000), { msg: "{m}m {s}s", params: { m: 1, s: "05" } });
  assert.deepEqual(formatDuration(3_900_000), { msg: "{h}h {m}m", params: { h: 1, m: "05" } });
  assert.deepEqual(formatDuration(2 * 86_400_000 + 3 * 3_600_000 + 59_000), { msg: "{d}d {h}h", params: { d: 2, h: 3 } });
  assert.deepEqual(formatDuration(-5), { msg: "{s}s", params: { s: 0 } });
});

test("an unseen done shows its time and turns silent once seen, a starting node never counts", () => {
  const work = { worked_ms: 90_000, since_ms: null };
  const unseen = buildFlow(reply([graphNode({ status: "idle", turn: 4, seen_turn: 3, work })])).nodes[0];
  assert.ok(unseen !== undefined);
  assert.equal(unseen.shown, "done");
  assert.deepEqual(workShown(unseen.shown, unseen.work, T0), { kind: "ended", ms: 90_000 });
  const seen = buildFlow(reply([graphNode({ status: "idle", turn: 4, seen_turn: 4, work })])).nodes[0];
  assert.ok(seen !== undefined);
  assert.equal(workShown(seen.shown, seen.work, T0), null);
  // 刚派出去：hc 没给状态、没认出 agent；旧 serve 没有 work 键。
  const starting = buildFlow(reply([graphNode({ status: null, agent: "zsh" })])).nodes[0];
  assert.ok(starting !== undefined);
  assert.equal(starting.status, "starting");
  assert.equal(starting.work, null);
  assert.equal(workShown(starting.shown, starting.work, T0), null);
});

test("a node the shared snapshot says is not working shows no time, even if the graph reply still has a segment", () => {
  // 两个接口各有各的 3 秒轮询，快照（左栏 / 面板标题栏 / 协作图共用）与 `/api/flow/graph` 的 `work` 可能差一拍。
  // 时长只认快照说的状态：快照说「等待中」，图上就算还带着一段正在走的 work 也不显示（用户 2026-12-10）。
  const instances = {
    terminals: [
      { address: "t0", status: "idle", state: "live", agent: "pi" },
      { address: "t1", status: "working", state: "live", agent: "pi" },
    ],
    tree: [{ parent: { address: "t0", status: "idle", state: "live", agent: "pi", staff: "s-t0" }, children: [{ address: "t1", children: [] }] }],
  };
  const statuses = instanceIcons(instances, (p) => p.staff != null, new Map());
  const flow = buildFlow(
    reply([
      // 图这一拍还当它在干活（work 段正在走）；快照已经说它在下级之上等待。
      graphNode({ address: "t0", kind: "root", status: "working", turn: 3, seen_turn: 3, work: { worked_ms: 10_000, since_ms: T0 - 5_000 } }),
      graphNode({ address: "t1", parent: "t0", reports_to: "t0", status: "working", work: { worked_ms: 0, since_ms: T0 - 3_000 } }),
    ]),
    new Map(),
    T0,
    statuses,
  );
  const [commander, report] = flow.nodes;
  assert.ok(commander !== undefined && report !== undefined);
  assert.equal(commander.stateName, "waiting");
  assert.equal(commander.waiting, true);
  // 图这一拍确实还带着一段正在走的 work：先确认这段 work 本身会显示成计时，再确认「等待中」把它挡掉——
  // 两拍的 `work` 与状态差一拍时，宁可没有时长，也不能让等待中的节点走秒。
  assert.equal(nodeWork({ ...commander, waiting: false, shown: "working" }, T0)?.kind, "live");
  assert.equal(nodeWork({ ...commander, shown: "working" }, T0), null);
  assert.equal(nodeWork(commander, T0), null);
  // 快照说它在工作，但图这一拍的 work 还没开始：宁可不显示，也不显示一个 0。
  const stale = buildFlow(
    reply([graphNode({ address: "t1", status: "done", work: { worked_ms: 41_000, since_ms: null } })]),
    new Map(),
    T0,
    new Map([["t1", { name: "working", cls: "w", label: "working" }]]),
  );
  const one = stale.nodes[0];
  assert.ok(one !== undefined);
  assert.equal(one.shown, "working");
  assert.equal(nodeWork(one, T0), null);
});
