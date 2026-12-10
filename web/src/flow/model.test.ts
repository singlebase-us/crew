// model.ts 的单元测试（PLAN §4.16 验收）。
// 跑法：make web-test（node --experimental-strip-types --test 'web/src/flow/*.test.ts'）。

import assert from "node:assert/strict";
import { test } from "node:test";
import type { FlowGraphNode, FlowGraphReply } from "../api/types";
import claudeError from "../shell/fixtures/hc-ls-claude-code-error.json" with { type: "json" };
import piError from "../shell/fixtures/hc-ls-error.json" with { type: "json" };
import { iconsWithReports, instanceIcons, statusIconFor, statusIconWithReports, type StatusIcon } from "../shell/instStatus.ts";
import {
  buildFlow,
  fillViewport,
  isStarting,
  boundsWithPins,
  boxExit,
  fitBounds,
  freeCurve,
  glideShape,
  layoutFlow,
  litPath,
  NODE_GAP,
  parseLayout,
  parsePins,
  RANK_GAP,
  refitKey,
  sCurve,
  shapeMoved,
  type Shape,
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

test("a real hc error sample is blocked in the flow, both with and without the snapshot", () => {
  const written = new Map<string, number>();
  for (const sample of [piError, claudeError]) {
    const instances = { ...sample, tree: [] };
    const reply: FlowGraphReply = {
      generated_ms: 0,
      nodes: sample.terminals.map((terminal) => ({
        ...node(terminal.address, null, terminal.status),
        ...terminal,
      })),
      others: [],
    };
    const snapshot = instanceIcons(instances, () => false, written);
    for (const statuses of [null, snapshot]) {
      const flow = buildFlow(reply, written, reply.generated_ms, statuses);
      for (const terminal of sample.terminals) {
        const card = flow.nodes.find((n) => n.address === terminal.address);
        const context = `${terminal.agent} ${statuses ? "with" : "without"} snapshot`;
        assert.ok(card, context);
        assert.equal(card.status, "blocked", context);
        assert.equal(card.shown, "error", context);
        assert.equal(card.stateName, statuses ? "blocked" : null, context);
        assert.equal(card.stateLabel, statuses ? "error" : null, context);
      }
    }
  }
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

// ---- #296 改版：同一帧切换与重排过渡 ----

test("a node that stops working lets its path go in the same reply, as its chip says done", () => {
  // 有人在工作：从根到它的整条父链点亮，它的上级显示「等待中」但仍在亮着的路径上。
  const working = buildFlow(graph({ a1: "working" }));
  const before = (k: string) => working.nodes.find((n) => n.address === k);
  assert.deepEqual(lit(working), { nodes: ["a", "a1", "r"], links: ["a>a1", "r>a"] });
  assert.equal(before("a")?.waiting, true);
  assert.equal(before("a")?.lit, true);
  // 用户 2026-12-10：离开 working 的那一帧，光带、logo 着色、连线、胶囊一起换，没有滞留。
  const done = buildFlow(graph({ a1: "done" }));
  const after = done.nodes.find((n) => n.address === "a1");
  assert.equal(after?.status, "done");
  assert.equal(after?.lit, false);
  assert.equal(after?.waiting, false);
  assert.deepEqual(lit(done), { nodes: [], links: [] });
});

function shape(pos: Record<string, [number, number]>): Shape {
  return {
    layout: "tree",
    pos: new Map(Object.entries(pos).map(([k, [x, y]]) => [k, { x, y }])),
    W: 10,
    H: 10,
    width: 100,
    height: 100,
  };
}

test("glideShape slides the nodes that stay and puts new ones straight in place", () => {
  const from = shape({ r: [0, 0], a: [100, 0] });
  const to = shape({ r: [0, 0], a: [100, 40], b: [100, 0] });
  assert.equal(shapeMoved(from, to), true);
  const mid = glideShape(from, to, 0.5);
  assert.deepEqual(mid.pos.get("a"), { x: 100, y: 20 });
  assert.deepEqual(mid.pos.get("b"), { x: 100, y: 0 });
  assert.equal(glideShape(from, to, 1), to);
});

test("a layout where nothing moved, or a switch of layout, does not glide", () => {
  const a = shape({ r: [0, 0], a: [100, 0] });
  assert.equal(shapeMoved(a, shape({ r: [0, 0], a: [100, 0], b: [100, 30] })), false);
  assert.equal(shapeMoved(a, { ...shape({ r: [0, 0], a: [100, 40] }), layout: "radial" }), false);
});

// ---- #296 demo 第二轮：等待中、环形 / 有机、曲线、拖动位置 ----

test("a node that is idle or done while someone below it works is waiting, and the working one is not", () => {
  const flow = buildFlow(graph({ r: "done", a: "idle", a1: "working", b: "blocked", b1: "working" }));
  const by = (k: string) => flow.nodes.find((n) => n.address === k);
  assert.equal(by("r")?.waiting, true);
  assert.equal(by("a")?.waiting, true);
  assert.equal(by("a1")?.waiting, false);
  // 受阻的照旧显示受阻；旁支上没人干活的不等。
  assert.equal(by("b")?.waiting, false);
  assert.equal(by("a2")?.waiting, false);
});

test("the view covers nodes dragged outside the layout", () => {
  const shape = { pos: new Map([["r", { x: 0, y: 0 }], ["a", { x: 400, y: 0 }]]), W: 100, H: 40, width: 500, height: 40 };
  // 一个拖到上方很远处、一个拖到右下角以外；不在图上的地址不算。
  const pins = new Map([["r", { x: 0, y: -1500 }], ["a", { x: 5000, y: 4000 }], ["gone", { x: -9000, y: -9000 }]]);
  const bounds = boundsWithPins(shape, pins);
  assert.deepEqual(bounds, { x: 0, y: -1500, w: 5100, h: 5540 });
  const box = { w: 1200, h: 800 };
  const view = fitBounds(box, bounds, { margin: 16, reserve: 0, minZoom: 0.05, maxZoom: 1 });
  for (const p of pins.values()) {
    if (p.x < 0) continue; // 不在图上的那个
    const sx = view.x + p.x * view.zoom;
    const sy = view.y + p.y * view.zoom;
    assert.ok(sx >= 0 && sx + shape.W * view.zoom <= box.w, `x ${sx}`);
    assert.ok(sy >= 0 && sy + shape.H * view.zoom <= box.h, `y ${sy}`);
  }
  // 没拖过时就是布局本身。
  assert.deepEqual(boundsWithPins(shape, new Map()), { x: 0, y: 0, w: 500, h: 40 });
});

test("releasing a dragged node does not refit the view, but a resize, a new layout or a reset does", () => {
  const shape = { layout: "tree" as const, pos: new Map([["r", { x: 0, y: 0 }], ["a", { x: 400, y: 0 }]]), W: 100, H: 40, width: 500, height: 40 };
  const box = { w: 1200, h: 800 };
  const before = new Map<string, { x: number; y: number }>();
  const released = new Map([["a", { x: 400, y: -300 }]]);
  const opt = { margin: 16, reserve: 0, minZoom: 0.05, maxZoom: 1 };
  // 松手把节点放到布局上方：按位置算出的视口确实变了（#436 的跳动就是它被套用），重铺的键不变。
  assert.notDeepEqual(fitBounds(box, boundsWithPins(shape, released), opt), fitBounds(box, boundsWithPins(shape, before), opt));
  const key = refitKey(box, shape, 0);
  const moved: Shape = { ...shape, pos: new Map([["r", { x: 0, y: 0 }], ["a", { x: 400, y: -300 }]]) };
  assert.equal(refitKey(box, moved, 0), key);
  // 容器尺寸、布局、布局范围、整张换掉位置表（epoch）都会重铺。
  assert.notEqual(refitKey({ w: 1199, h: 800 }, shape, 0), key);
  assert.notEqual(refitKey({ w: 1200, h: 801 }, shape, 0), key);
  assert.notEqual(refitKey(box, { ...shape, layout: "radial" }, 0), key);
  assert.notEqual(refitKey(box, { ...shape, width: 900 }, 0), key);
  assert.notEqual(refitKey(box, { ...shape, height: 140 }, 0), key);
  assert.notEqual(refitKey(box, shape, 1), key);
});

function overlaps(shape: Shape): string[] {
  const out: string[] = [];
  const list = [...shape.pos];
  for (let i = 0; i < list.length; i++) {
    for (let j = i + 1; j < list.length; j++) {
      const [ka, a] = list[i] as [string, { x: number; y: number }];
      const [kb, b] = list[j] as [string, { x: number; y: number }];
      if (Math.abs(a.x - b.x) < shape.W && Math.abs(a.y - b.y) < shape.H) out.push(`${ka}/${kb}`);
    }
  }
  return out;
}

test("the radial layout places every node, overlaps none, and repeats exactly", () => {
  const nodes = buildFlow(graph()).nodes;
  for (const layout of ["radial"] as const) {
    const one = layoutFlow({ nodes }, layout, { W: 288, H: 58 });
    const two = layoutFlow({ nodes }, layout, { W: 288, H: 58 });
    assert.equal(one.pos.size, nodes.length, layout);
    assert.deepEqual(overlaps(one), [], layout);
    assert.deepEqual([...one.pos], [...two.pos], layout);
    assert.equal(Math.min(...[...one.pos.values()].map((p) => p.x)), 0, layout);
    assert.equal(Math.min(...[...one.pos.values()].map((p) => p.y)), 0, layout);
  }
});

test("the tree layout leaves room between neighbours and between layers", () => {
  // 用户 2026-12-10：树视图太挤，同一列上下 21、相邻两层 104（原来是 14 / 80）。量的是节点盒子之间的空地。
  const nodes = buildFlow(graph()).nodes;
  const shape = layoutFlow({ nodes }, "tree", { W: 288, H: 58 });
  const at = (k: string) => shape.pos.get(k);
  const a1 = at("a1");
  const a2 = at("a2");
  const a = at("a");
  const r = at("r");
  assert.ok(a1 && a2 && a && r);
  assert.equal(Math.abs(a1.y - a2.y) - 58, NODE_GAP);
  assert.equal(a.x - (r.x + 288), RANK_GAP);
  assert.equal(NODE_GAP, 21);
  assert.equal(RANK_GAP, 104);
});

test("the radial layout puts the root in the middle of its ring", () => {
  const nodes = buildFlow(graph()).nodes;
  const shape = layoutFlow({ nodes }, "radial", { W: 288, H: 58 });
  const r = shape.pos.get("r");
  assert.ok(r !== undefined);
  const xs = [...shape.pos.values()].map((p) => p.x);
  assert.ok(r.x > Math.min(...xs) && r.x < Math.max(...xs), "root is not on the edge");
});

test("curves leave and enter the ports horizontally, free curves start on the box borders", () => {
  assert.equal(sCurve({ x: 0, y: 0 }, { x: 200, y: 50 }), "M0,0 C100,0 100,50 200,50");
  // 子节点在父节点左边：控制点仍往外伸。
  assert.equal(sCurve({ x: 100, y: 0 }, { x: 40, y: 0 }), "M100,0 C148,0 -8,0 40,0");
  assert.deepEqual(boxExit({ x: 0, y: 0, w: 100, h: 40 }, { x: 300, y: 20 }), { x: 100, y: 20 });
  assert.deepEqual(boxExit({ x: 0, y: 0, w: 100, h: 40 }, { x: 50, y: -100 }), { x: 50, y: 0 });
  assert.match(freeCurve({ x: 0, y: 0, w: 100, h: 40 }, { x: 300, y: 0, w: 100, h: 40 }), /^M100,20 C.* 300,20$/);
});

test("stored positions keep only finite numbers and survive bad data", () => {
  assert.deepEqual([...parsePins('{"t1":{"x":10,"y":-4},"t2":{"x":"a","y":1},"t3":null}')], [["t1", { x: 10, y: -4 }]]);
  assert.equal(parsePins("not json").size, 0);
  assert.equal(parsePins("[1,2]").size, 0);
  assert.equal(parsePins(null).size, 0);
  assert.equal(parseLayout("organic"), "tree");
  assert.equal(parseLayout("stages"), "tree");
  assert.equal(parseLayout("radial"), "radial");
  assert.equal(parseLayout("weird"), "tree");
});

test("waiting matches the sidebar and the pane title bar", () => {
  // 「等待中」三处一致（用户 2026-12-10）：协作图的 `FlowNode.waiting`、左栏的 `statusIconWithReports`、
  // 面板标题栏的 `iconsWithReports` 对同一批输入必须给同一个结论。树：r ← a ← a1、a2；r ← b ← b1。
  // 「starting」表示刚派出去、hc 还没认出来（status 为空、agent 是前台的 zsh）：启动中不能被改成等待中
  // （评审 P2-1）。组头 r 带 `crew.staff`，所以它也是 crew 实例，三处都按 crew 实例判。
  const words = [null, "idle", "done", "working", "blocked", "error", "weird", "starting"];
  const tree = [
    { address: "a", children: [{ address: "a1", children: [] }, { address: "a2", children: [] }] },
    { address: "b", children: [{ address: "b1", children: [] }] },
  ];
  const statusOf = (w: string | null) => (w === "starting" ? null : w);
  const agentOf = (w: string | null) => (w === "starting" ? "zsh" : "pi");
  for (const r of words) {
    for (const a of words) {
      for (const a1 of words) {
        const words6: Record<string, string | null> = { r, a, a1, a2: "idle", b: "done", b1: "idle" };
        const g = graph(Object.fromEntries(Object.entries(words6).map(([k, v]) => [k, statusOf(v)])));
        for (const n of g.nodes) {
          n.agent = agentOf(words6[n.address] ?? null);
          if (n.address === "r") n.staff = "s-r";
        }
        const flow = buildFlow(g);
        const raw: Record<string, string | null> = Object.fromEntries(Object.entries(words6).map(([k, v]) => [k, statusOf(v)]));
        const own = new Map<string, StatusIcon>(
          Object.entries(words6).map(([k, v]) => [k, statusIconFor(statusOf(v), "live", true, agentOf(v))]),
        );
        const pane = iconsWithReports(own, [{ parent: { address: "r" }, children: tree }], (k) => raw[k]);
        for (const address of ["r", "a"]) {
          const kids = address === "r" ? tree : (tree[0]?.children ?? []);
          const node = flow.nodes.find((n) => n.address === address);
          const descendants = (function collect(list: typeof tree): (string | null)[] {
            return list.flatMap((n) => [raw[n.address] ?? null, ...collect(n.children)]);
          })(kids);
          const sidebar = statusIconWithReports(own.get(address) as StatusIcon, descendants);
          const label = `${address}: r=${String(r)} a=${String(a)} a1=${String(a1)}`;
          assert.equal(node?.waiting ?? false, sidebar.name === "waiting", label);
          assert.equal(pane.get(address)?.name === "waiting", sidebar.name === "waiting", label);
          // 启动中两边都还是启动中，不被下级盖掉。
          assert.equal(node?.status === "starting", sidebar.name === "starting", label);
        }
      }
    }
  }
});

test("a snapshot that is empty or forks from the graph never leaves an idle card looking lit", () => {
  // 评审第三轮 P0-1：`waiting` 只信快照、`lit` 只看图，两者缺一个就会出现「空闲 / 完成的卡片在亮着的链路上、
  // 却说自己不是等待中」——配上工作中的整圈蓝就是「绿胶囊 + 蓝圈」。所以按地址逐个回退：
  // 快照里有这个地址就信它，没有就按图自己的父链推。
  const g = graph({ r: "idle", a: "done", a1: "working" });
  // `/api/instances` 还没回来：`App` 传的是 `null`，但空 Map 也要走同一条回退路。
  const empty = buildFlow(g, new Map(), g.generated_ms, new Map());
  const by = (flow: ReturnType<typeof buildFlow>, k: string) => flow.nodes.find((n) => n.address === k);
  assert.equal(by(empty, "a1")?.status, "working");
  assert.equal(by(empty, "a")?.waiting, true, "empty snapshot");
  assert.equal(by(empty, "r")?.waiting, true, "empty snapshot");
  assert.equal(by(empty, "a")?.lit, true);
  // 快照只认识一部分地址：认得的照快照，不认得的照图。
  const partial = buildFlow(g, new Map(), g.generated_ms, new Map([["a1", { name: "working", cls: "w", label: "working" }]]));
  assert.equal(by(partial, "a")?.waiting, true, "partial snapshot");
  assert.equal(by(partial, "r")?.waiting, true, "partial snapshot");
  // 两棵树分叉：左栏那棵树说 a 已经完成、没在等，图的父链却把 a 点亮（a1 的汇报对象是 a）。
  // 这时快照说了算（`waiting` 为假），卡片能不能围蓝只看它自己是不是在工作——规则在 `arch.test.ts`。
  const fork = buildFlow(
    g,
    new Map(),
    g.generated_ms,
    new Map([
      ["a", { name: "done", cls: "d", label: "done" }],
      ["a1", { name: "working", cls: "w", label: "working" }],
    ]),
  );
  assert.equal(by(fork, "a")?.status, "done");
  assert.equal(by(fork, "a")?.waiting, false);
  assert.equal(by(fork, "a")?.lit, true);
});

test("the flow takes its chips and glow from the one status snapshot the sidebar reads", () => {
  // 三处共用状态快照（用户 2026-12-10「蓝和绿没同步切换」）：`App` 的 `instanceStatus` 一次算完，协作图的
  // 胶囊、光带、连线都按它画，所以同一个 agent 不可能一边已绿、一边还蓝。这里喂一份 `/api/instances`，
  // 左栏（`instanceIcons`）与协作图（`buildFlow` 的 `statuses`）逐字一致。
  const instances = {
    terminals: [
      { address: "r", status: "idle", state: "live", agent: "pi" },
      { address: "a", status: "working", state: "live", agent: "pi" },
      { address: "a1", status: "done", state: "live", agent: "claude", turn: 4, seen_turn: 3 },
      { address: "a2", status: null, state: "live", agent: "zsh" },
      { address: "b", status: "error", state: "live", agent: "codex" },
      { address: "b1", status: "weird", state: "live", agent: "opencode" },
    ],
    tree: [
      {
        parent: { address: "r", status: "idle", state: "live", agent: "pi", staff: "s-r" },
        children: [
          { address: "a", children: [{ address: "a1", children: [] }, { address: "a2", children: [] }] },
          { address: "b", children: [{ address: "b1", children: [] }] },
        ],
      },
    ],
  };
  const sidebar = instanceIcons(instances, (p) => p.staff != null, new Map());
  const g = graph({ r: "idle", a: "working", a1: "done", a2: null, b: "error", b1: "weird" });
  g.nodes.find((n) => n.address === "a2")!.agent = "zsh";
  g.nodes.find((n) => n.address === "b1")!.agent = "opencode";
  for (const n of g.nodes) if (n.address === "r") n.staff = "s-r";
  const flow = buildFlow(g, new Map(), g.generated_ms, sidebar);
  for (const n of flow.nodes) {
    const icon = sidebar.get(n.address);
    assert.ok(icon !== undefined, n.address);
    assert.equal(n.stateName, icon.name, n.address);
    assert.equal(n.stateLabel, icon.label, n.address);
    assert.equal(n.waiting, icon.name === "waiting", n.address);
    assert.equal(n.status === "working", icon.name === "working", n.address);
  }
  const by = (k: string) => flow.nodes.find((n) => n.address === k);
  // 组头自己空闲、下级在工作：左栏说「等待中」，图上也等，而且照样在亮着的路径上。
  assert.equal(by("r")?.waiting, true);
  assert.equal(by("r")?.lit, true);
  // 启动中、出错、认不出的词都照左栏画。
  assert.equal(by("a2")?.status, "starting");
  assert.equal(by("b")?.status, "blocked");
  assert.equal(by("b")?.shown, "error");
  assert.equal(by("b1")?.stateName, "unknown");
  // 图上没有的地址（旧图、刚结束的终端）照图自己的回复算，不会因为缺快照就变空。
  const solo = buildFlow(g, new Map(), g.generated_ms, new Map([["a", { name: "working", cls: "w", label: "working" }]]));
  assert.equal(solo.nodes.find((n) => n.address === "a")?.status, "working");
  assert.equal(solo.nodes.find((n) => n.address === "a")?.stateName, "working");
  assert.equal(solo.nodes.find((n) => n.address === "r")?.stateName, null);
});
