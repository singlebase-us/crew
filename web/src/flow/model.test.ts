// model.ts 的单元测试（PLAN §4.16 验收）。
// 跑法：make web-test（node --experimental-strip-types --test 'web/src/flow/*.test.ts'）。

import assert from "node:assert/strict";
import { test } from "node:test";
import type { FlowGraphNode, FlowGraphReply } from "../api/types";
import {
  buildFlow,
  fillViewport,
  litPath,
  normalizeStatus,
  parseDockOpen,
  sortByStatus,
  type Status,
} from "./model.ts";

function node(address: string, parent: string | null, status: string | null, kind: "root" | "staff" = "staff"): FlowGraphNode {
  return {
    address, kind, parent, present: true, cycle: false, name: `${address}-name`, where: "p / 1", agent: "pi",
    state: "live", status, staff: kind === "staff" ? `s-${address}` : null, title: null, model: null,
  };
}

// r ─┬─ a ─┬─ a1
//    │     └─ a2
//    └─ b ─── b1
function graph(status: Record<string, string | null> = {}): FlowGraphReply {
  const s = (k: string) => status[k] ?? "idle";
  return {
    generated_ms: 1_000_000,
    nodes: [
      node("r", null, s("r"), "root"),
      node("a", "r", s("a")), node("a1", "a", s("a1")), node("a2", "a", s("a2")),
      node("b", "r", s("b")), node("b1", "b", s("b1")),
    ],
    others: [],
  };
}

const lit = (flow: ReturnType<typeof buildFlow>) => ({
  nodes: flow.nodes.filter((n) => n.lit).map((n) => n.address).sort(),
  links: flow.links.filter((l) => l.lit).map((l) => `${l.from}>${l.to}`).sort(),
});

test("unknown_status_drawn_as_idle", () => {
  assert.equal(normalizeStatus("error"), "idle");
  assert.equal(normalizeStatus("weird"), "idle");
  assert.equal(normalizeStatus(null), "idle");
  assert.equal(normalizeStatus(undefined), "idle");
  for (const s of ["working", "blocked", "done", "idle"]) assert.equal(normalizeStatus(s), s);
  const flow = buildFlow(graph({ a: "starting", b: null }));
  const a = flow.nodes.find((n) => n.address === "a");
  assert.equal(a?.status, "idle");
  assert.equal(a?.rawStatus, "starting");
});

test("status_rank_blocked_working_done_idle", () => {
  const list: { id: string; status: Status }[] = [
    { id: "1", status: "idle" }, { id: "2", status: "done" }, { id: "3", status: "working" },
    { id: "4", status: "blocked" }, { id: "5", status: "working" },
  ];
  assert.deepEqual(sortByStatus(list).map((x) => x.id), ["4", "3", "5", "2", "1"]);
});

test("lit_path_from_root_to_working", () => {
  const flow = buildFlow(graph({ a1: "working" }));
  assert.deepEqual(lit(flow), { nodes: ["a", "a1", "r"], links: ["a>a1", "r>a"] });
});

test("lit_path_union_of_working_nodes", () => {
  const flow = buildFlow(graph({ a2: "working", b1: "working" }));
  assert.deepEqual(lit(flow), { nodes: ["a", "a2", "b", "b1", "r"], links: ["a>a2", "b>b1", "r>a", "r>b"] });
  // 坏数据成环也不卡死。
  const loop = litPath([
    { address: "x", parent: "y", status: "working" },
    { address: "y", parent: "x", status: "idle" },
  ]);
  assert.deepEqual([...loop].sort(), ["x", "y"]);
});

test("build_flow_keeps_unknown_parents_out_of_links", () => {
  const g = graph();
  g.nodes.push(node("orphan", "gone", "idle"));
  const flow = buildFlow(g);
  assert.equal(flow.nodes.length, 7);
  assert.ok(!flow.links.some((l) => l.to === "orphan"));
});

test("others_sort_agent_not_crew_first_then_address", () => {
  const g = graph();
  g.others = [
    { address: "t3", parent: "a", kind: "terminal", name: null, agent: null, state: "live", where: null },
    { address: "t2", parent: "a", kind: "agent_not_crew", name: null, agent: "pi", state: "live", where: null },
    { address: "t1", parent: "b", kind: "agent_not_crew", name: null, agent: "claude", state: "live", where: null },
  ];
  assert.deepEqual(buildFlow(g).others?.map((o) => o.address), ["t1", "t2", "t3"]);
  g.others = null;
  assert.equal(buildFlow(g).others, null);
});

test("dock_defaults_to_collapsed", () => {
  assert.equal(parseDockOpen(null), false);
  assert.equal(parseDockOpen("0"), false);
  assert.equal(parseDockOpen("true"), false);
  assert.equal(parseDockOpen("1"), true);
});

test("fill_viewport_centres_small_graph_without_upscaling", () => {
  const opt = { margin: 16, reserve: 44, minZoom: 0.2, maxZoom: 1 };
  // 小图：不放大，两个方向都居中（右侧让出 44px 给缩放按钮）。
  assert.deepEqual(fillViewport({ w: 1368, h: 760 }, { w: 800, h: 200 }, opt), { x: 16 + (1368 - 32 - 44 - 800) / 2, y: 16 + (760 - 32 - 200) / 2, zoom: 1 });
  // 宽图：按宽度缩小，纵向居中。
  const wide = fillViewport({ w: 1000, h: 800 }, { w: 1848, h: 300 }, opt);
  assert.equal(wide.zoom, 0.5);
  assert.equal(wide.x, 16);
  assert.equal(wide.y, 16 + Math.round((768 - 150) / 2));
  // 缩到下限还放不下：从左上角起，不出现负偏移。
  assert.deepEqual(fillViewport({ w: 400, h: 300 }, { w: 9000, h: 9000 }, opt), { x: 16, y: 16, zoom: 0.2 });
  // 高度是瓶颈：按高度缩小（左右留白进去、右侧仍让出 reserve），不按宽度放大。
  const tall = fillViewport({ w: 800, h: 400 }, { w: 300, h: 1000 }, opt);
  assert.equal(tall.zoom, 0.368);
  assert.equal(tall.x, 16 + Math.round((800 - 32 - 44 - 300 * 0.368) / 2));
  assert.equal(tall.y, 16);
});

// ---- 汇报树（PLAN §4.33.3）----

test("edges follow reports_to, not the launcher", () => {
  // 启动关系：c 和 f 都由 c 启动；汇报关系：commander c → senior-be s → fe-dev f（三层）。
  const reply: FlowGraphReply = {
    generated_ms: 0,
    nodes: [
      { ...node("c", null, "idle"), reports_to: null, report_source: null, doing: null },
      { ...node("s", "c", "working"), reports_to: "c", report_source: "label", doing: "reviewing the sidebar" },
      { ...node("f", "c", "idle"), reports_to: "s", report_source: "label", doing: "sidebar doing line" },
    ],
    others: [],
  };
  const flow = buildFlow(reply);
  assert.deepEqual(
    flow.links.map((l) => [l.from, l.to, l.fallback]),
    [
      ["c", "s", false],
      ["s", "f", false],
    ],
  );
  assert.equal(flow.nodes.find((n) => n.address === "s")?.doing, "reviewing the sidebar");
});

test("a node without a report label gets no edge, a fallback edge is marked", () => {
  const reply: FlowGraphReply = {
    generated_ms: 0,
    nodes: [
      { ...node("c", null, "idle"), reports_to: null, report_source: null },
      { ...node("old", "c", "idle"), reports_to: null, report_source: null },
      { ...node("x", "c", "idle"), reports_to: "c", report_source: "commander" },
    ],
    others: [],
  };
  const flow = buildFlow(reply);
  assert.deepEqual(flow.links.map((l) => [l.from, l.to, l.fallback]), [["c", "x", true]]);
  assert.equal(flow.nodes.find((n) => n.address === "old")?.parent, null);
});

test("an older serve without reports_to still links by the launcher", () => {
  assert.deepEqual(buildFlow(graph()).links.map((l) => [l.from, l.to]).slice(0, 2), [
    ["r", "a"],
    ["a", "a1"],
  ]);
});
