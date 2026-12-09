// model.ts 的单元测试（PLAN §4.16 验收）。
// 跑法：make web-test（node --experimental-strip-types --test 'web/src/flow/*.test.ts'）。

import assert from "node:assert/strict";
import { test } from "node:test";
import type { FlowGraphNode, FlowGraphReply } from "../api/types";
import { statusIconFor } from "../shell/instStatus.ts";
import {
  buildFlow,
  fillViewport,
  isStarting,
  litPath,
  normalizeStatus,
  sortByStatus,
  type Status,
} from "./model.ts";

function node(
  address: string,
  parent: string | null,
  status: string | null,
  kind: "root" | "staff" = "staff",
  agent: string | null = "pi",
): FlowGraphNode {
  return {
    address, kind, parent, present: true, cycle: false, name: `${address}-name`, alias: null, where: "p / 1", agent,
    state: "live", status, staff: kind === "staff" ? `s-${address}` : null, title: null, model: null,
  };
}

// r ─┬─ a ─┬─ a1
//    │     └─ a2
//    └─ b ─── b1
function graph(status: Record<string, string | null> = {}): FlowGraphReply {
  // 显式给 `null` 就是「hc 没给状态」（刚启动的实例），没给这个键才是默认的 idle。
  const s = (k: string) => (k in status ? (status[k] ?? null) : "idle");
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

/** hc 还没认出 agent 的实例（`agent` 是前台程序名，比如 `zsh`）：这是「启动中」的真实形状。 */
function unseen(g: FlowGraphReply): FlowGraphReply {
  for (const n of g.nodes) n.agent = "zsh";
  return g;
}

const lit = (flow: ReturnType<typeof buildFlow>) => ({
  nodes: flow.nodes.filter((n) => n.lit).map((n) => n.address).sort(),
  links: flow.links.filter((l) => l.lit).map((l) => `${l.from}>${l.to}`).sort(),
});

test("error_status_drawn_as_blocked", () => {
  assert.equal(normalizeStatus("error"), "blocked");
});

test("unknown_status_drawn_as_idle", () => {
  assert.equal(normalizeStatus("weird"), "idle");
  assert.equal(normalizeStatus(null), "idle");
  assert.equal(normalizeStatus(undefined), "idle");
  for (const s of ["working", "blocked", "done", "idle"]) assert.equal(normalizeStatus(s), s);
  // hc 真给出陌生状态词（这里借 `starting`）仍是 idle，原词留在 `rawStatus`；「启动中」是另一条路（`isStarting`）。
  const flow = buildFlow(graph({ a: "starting", b: "weird" }));
  const a = flow.nodes.find((n) => n.address === "a");
  assert.equal(a?.status, "idle");
  assert.equal(a?.rawStatus, "starting");
  assert.equal(flow.nodes.find((n) => n.address === "b")?.status, "idle");
});

test("seen_done_node_drawn_idle_like_the_sidebar", () => {
  const g = graph({ a: "done", b: "done", a1: "working" });
  const at = (address: string) => {
    const found = g.nodes.find((n) => n.address === address);
    assert.ok(found);
    return found;
  };
  Object.assign(at("a"), { turn: 2, seen_turn: 2 });
  Object.assign(at("b"), { turn: 2, seen_turn: 1 });
  Object.assign(at("a1"), { turn: 4, seen_turn: 4 });
  const flow = buildFlow(g);
  const status = (address: string) => flow.nodes.find((n) => n.address === address)?.status;
  assert.equal(status("a"), "idle");
  assert.equal(status("b"), "done");
  assert.equal(status("a1"), "working");
  // 本页刚写的已读（轮询还没带回来）也算。
  assert.equal(buildFlow(g, new Map([["b", 2]])).nodes.find((n) => n.address === "b")?.status, "idle");
  assert.equal(flow.nodes.find((n) => n.address === "a")?.rawStatus, "done");
});

test("status_rank_blocked_working_done_starting_idle", () => {
  const list: { id: string; status: Status }[] = [
    { id: "1", status: "idle" }, { id: "2", status: "done" }, { id: "3", status: "working" },
    { id: "4", status: "blocked" }, { id: "5", status: "working" }, { id: "6", status: "starting" },
  ];
  assert.deepEqual(sortByStatus(list).map((x) => x.id), ["4", "3", "5", "2", "6", "1"]);
});

// ---- 启动中（PLAN §4.8）：刚启动、hc 还没认出来的 crew 实例 ----

test("starting_matches_the_sidebar_rule", () => {
  // 左栏与协作图必须同时进入「启动中」（PLAN §4.8）：两边各写一份判定（`model.ts` 只能 `import type`），
  // 这里对同一批输入比对结果，一边改了另一边没跟上就会挂。
  for (const status of [null, "", "idle", "working", "blocked", "done", "error", "weird"]) {
    for (const state of ["live", "finished", null]) {
      for (const kind of ["staff", "root"] as const) {
        for (const staff of ["s-a", null]) {
          for (const agent of [null, "", "zsh", "pi", "claude-code", "Codex"]) {
            const n = { kind, staff, state, agent, rawStatus: status };
            const crew = kind === "staff" || staff !== null;
            assert.equal(
              isStarting(n),
              statusIconFor(status, state, crew, agent).name === "starting",
              `status=${String(status)} state=${String(state)} kind=${kind} staff=${String(staff)} agent=${String(agent)}`,
            );
          }
        }
      }
    }
  }
});

test("starting_crew_instance_without_a_status_is_starting", () => {
  const flow = buildFlow(unseen(graph({ a: null, b: "idle" })));
  const a = flow.nodes.find((n) => n.address === "a");
  assert.equal(a?.status, "starting");
  assert.equal(a?.rawStatus, null);
  // hc 认出来了就以 hc 为准。
  assert.equal(flow.nodes.find((n) => n.address === "b")?.status, "idle");
});

test("starting_wins_over_the_seen_turn", () => {
  // 「启动中」先判，优先于完成 / 空闲（PLAN §4.8）：没有状态词的实例带着已读轮次也还是启动中。
  const g = unseen(graph({ a: null }));
  const a = g.nodes.find((n) => n.address === "a");
  assert.ok(a);
  Object.assign(a, { turn: 2, seen_turn: 1 });
  assert.equal(buildFlow(g).nodes.find((n) => n.address === "a")?.status, "starting");
});

test("starting_needs_a_live_crew_instance", () => {
  const g = unseen(graph({ a: null }));
  // 终端已不在（hc 不再列它，或已结束）：不能冒充启动中。
  const gone = g.nodes.find((n) => n.address === "a");
  if (gone !== undefined) gone.state = "finished";
  // 根节点没有 crew.staff（hc 认不出的陌生终端）也不算 crew 实例。
  const root = g.nodes.find((n) => n.address === "r");
  if (root !== undefined) root.staff = null;
  const flow = buildFlow(g);
  assert.equal(flow.nodes.find((n) => n.address === "a")?.status, "idle");
  assert.equal(flow.nodes.find((n) => n.address === "r")?.status, "idle");
});

test("starting_needs_an_agent_hc_has_not_recognised", () => {
  // 评审 P2：hc 认出 agent（pi / claude / codex）之后还没给状态，是无状态可报，照实画 idle，不能一直说启动中。
  const g = graph({ a: null });
  const a = g.nodes.find((n) => n.address === "a");
  if (a !== undefined) a.agent = "claude-code";
  const flow = buildFlow(g);
  assert.equal(flow.nodes.find((n) => n.address === "a")?.status, "idle");
});

test("starting_is_not_lit_like_working", () => {
  const flow = buildFlow(unseen(graph({ a: null })));
  assert.deepEqual(lit(flow), { nodes: [], links: [] });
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
    flow.links.map((l) => [l.from, l.to]),
    [
      ["c", "s"],
      ["s", "f"],
    ],
  );
  assert.equal(flow.nodes.find((n) => n.address === "s")?.doing, "reviewing the sidebar");
});

test("a node without a report label gets no edge, a fallback target is linked like any other", () => {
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
  assert.deepEqual(flow.links, [{ from: "c", to: "x", lit: false }]);
  assert.equal(flow.nodes.find((n) => n.address === "old")?.parent, null);
});

test("an older serve without reports_to still links by the launcher", () => {
  assert.deepEqual(buildFlow(graph()).links.map((l) => [l.from, l.to]).slice(0, 2), [
    ["r", "a"],
    ["a", "a1"],
  ]);
});
