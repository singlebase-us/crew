// model.ts 的单元测试（PLAN §4.16 验收）。
// 跑法：make web-test（node --experimental-strip-types --test 'web/src/flow/*.test.ts'）。

import assert from "node:assert/strict";
import { test } from "node:test";
import type { FlowActivityReply, FlowGraphNode, FlowGraphReply } from "../api/types";
import {
  HOT_MS,
  PILL_TRIES,
  WARM_MS,
  buildFlow,
  curveAt,
  edgeAge,
  litPath,
  messageEdges,
  messageWidth,
  messagesOf,
  msgCurve,
  neighbours,
  normalizeStatus,
  fillViewport,
  fullscreenApiUsable,
  nextModeOnChange,
  parseDockOpen,
  parseDockTab,
  parseMessageMode,
  placePills,
  sortByStatus,
  type FlowMessage,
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
  const flow = buildFlow(graph({ a: "starting", b: null }), null, "disabled");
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
  const flow = buildFlow(graph({ a1: "working" }), null, "disabled");
  assert.deepEqual(lit(flow), { nodes: ["a", "a1", "r"], links: ["a>a1", "r>a"] });
});

test("lit_path_union_of_working_nodes", () => {
  const flow = buildFlow(graph({ a2: "working", b1: "working" }), null, "disabled");
  assert.deepEqual(lit(flow), { nodes: ["a", "a2", "b", "b1", "r"], links: ["a>a2", "b>b1", "r>a", "r>b"] });
  // 坏数据成环也不卡死。
  const loop = litPath([
    { address: "x", parent: "y", status: "working" },
    { address: "y", parent: "x", status: "idle" },
  ]);
  assert.deepEqual([...loop].sort(), ["x", "y"]);
});

test("edge_age_buckets_90s_and_10min", () => {
  const now = 10_000_000;
  assert.equal(HOT_MS, 90_000);
  assert.equal(WARM_MS, 600_000);
  assert.equal(edgeAge(now, now), "hot");
  assert.equal(edgeAge(now - 90_000, now), "hot");
  assert.equal(edgeAge(now - 90_001, now), "warm");
  assert.equal(edgeAge(now - 600_000, now), "warm");
  assert.equal(edgeAge(now - 600_001, now), "cold");
  const activity: FlowActivityReply = {
    generated_ms: now,
    sessions: [],
    edges: [
      { from: "a", to: "a1", count: 2, last_ms: now - 1_000, seen_by: "sender" },
      { from: "a1", to: "b", count: 1, last_ms: now - 300_000, seen_by: "receiver" },
      { from: "b", to: "r", count: 5, last_ms: now - 3_600_000, seen_by: "sender" },
      { from: "a", to: "gone", count: 1, last_ms: now, seen_by: "sender" },
    ],
    activity: [],
  };
  const flow = buildFlow(graph(), activity, "ok");
  assert.deepEqual(
    flow.messages.map((m) => `${m.from}>${m.to}:${m.age}`),
    ["a>a1:hot", "a1>b:warm", "b>r:cold"],
  );
});

test("activity_missing_means_no_edges", () => {
  for (const state of ["loading", "disabled"] as const) {
    const flow = buildFlow(graph({ a: "working" }), null, state);
    assert.deepEqual(flow.messages, []);
    assert.deepEqual(flow.log, []);
    assert.equal(flow.activity, state);
    assert.ok(flow.nodes.every((n) => n.session === null));
    assert.equal(flow.nodes.length, 6);
    assert.equal(flow.links.length, 5);
  }
});

// ---- 消息线（FL3）----

const m = (from: string, to: string, count = 1, age: FlowMessage["age"] = "hot"): FlowMessage => ({
  from, to, count, lastMs: 0, age, seenBy: "sender",
});
const MSGS = { messages: [m("r", "a", 3, "cold"), m("a", "a1", 1, "hot"), m("b1", "a2", 2, "warm"), m("a2", "b", 5, "hot")] };
const pairs = (list: { from: string; to: string }[]) => list.map((x) => `${x.from}>${x.to}`).sort();

test("message_edges_off_draws_nothing", () => {
  assert.deepEqual(messageEdges(MSGS, null, "off"), []);
  assert.deepEqual(messageEdges(MSGS, "a", "off"), []);
});

test("message_edges_hover_only_touching_focus", () => {
  assert.deepEqual(messageEdges(MSGS, null, "hover"), [], "没有焦点就不画");
  assert.deepEqual(pairs(messageEdges(MSGS, "a", "hover")), ["a>a1", "r>a"]);
  assert.deepEqual(pairs(messageEdges(MSGS, "a2", "hover")), ["a2>b", "b1>a2"]);
  assert.deepEqual(messageEdges(MSGS, "b1-none", "hover"), []);
  assert.ok(messageEdges(MSGS, "a", "hover").every((x) => !x.dim));
});

test("message_edges_all_draws_every_message", () => {
  const all = messageEdges(MSGS, null, "all");
  assert.equal(all.length, 4);
  assert.ok(all.every((x) => !x.dim));
  // 旧的先画、新的压在上面。
  assert.deepEqual(all.map((x) => x.age), ["cold", "warm", "hot", "hot"]);
  // 有焦点时不相连的变淡，并且先画。
  const focused = messageEdges(MSGS, "a", "all");
  assert.deepEqual(pairs(focused.filter((x) => x.dim)), ["a2>b", "b1>a2"]);
  assert.deepEqual(focused.map((x) => x.dim), [true, true, false, false]);
});

test("message_edge_width_log_scaled_capped_at_4", () => {
  assert.equal(messageWidth(1), 1);
  assert.ok(Math.abs(messageWidth(2) - 1.9) < 1e-9);
  assert.ok(Math.abs(messageWidth(4) - 2.8) < 1e-9);
  assert.equal(messageWidth(16), 4);
  assert.equal(messageWidth(1000), 4);
  assert.equal(messageWidth(0), 1, "坏数据不出负宽");
  assert.equal(messageEdges(MSGS, "a2", "hover").find((x) => x.to === "b")?.width, messageWidth(5));
});

test("message_mode_defaults_to_hover", () => {
  assert.equal(parseMessageMode(null), "hover");
  assert.equal(parseMessageMode("weird"), "hover");
  assert.equal(parseMessageMode("off"), "off");
  assert.equal(parseMessageMode("all"), "all");
  assert.equal(parseMessageMode("hover"), "hover");
});

test("dock_defaults_to_collapsed_log", () => {
  assert.equal(parseDockTab(null), "log");
  assert.equal(parseDockTab("weird"), "log");
  assert.equal(parseDockTab("others"), "others");
  assert.equal(parseDockOpen(null), false);
  assert.equal(parseDockOpen("0"), false);
  assert.equal(parseDockOpen("true"), false);
  assert.equal(parseDockOpen("1"), true);
});

test("fullscreen_api_needs_enabled_document_and_method", () => {
  const el = { requestFullscreen: () => Promise.resolve() };
  assert.equal(fullscreenApiUsable({ fullscreenEnabled: true }, el), true);
  // iframe 没给 allowfullscreen、或老 WebView 只有带前缀的版本：退到视口内铺满。
  assert.equal(fullscreenApiUsable({ fullscreenEnabled: false }, el), false);
  assert.equal(fullscreenApiUsable({}, el), false);
  assert.equal(fullscreenApiUsable({ fullscreenEnabled: true }, {}), false);
});

test("fullscreen_change_tracks_own_element_only", () => {
  const el = {};
  assert.equal(nextModeOnChange("off", el, el), "api");
  assert.equal(nextModeOnChange("api", null, el), "off");
  // 别的元素进入 / 退出全屏不动视口内铺满的状态。
  assert.equal(nextModeOnChange("fallback", null, el), "fallback");
  assert.equal(nextModeOnChange("off", {}, el), "off");
  assert.equal(nextModeOnChange("api", {}, el), "off");
});

test("neighbours_are_parent_children_and_peers", () => {
  const flow = { ...buildFlow(graph(), null, "disabled"), ...MSGS };
  assert.equal(neighbours(flow, null), null);
  assert.deepEqual([...(neighbours(flow, "a") ?? [])].sort(), ["a", "a1", "a2", "r"]);
  assert.deepEqual([...(neighbours(flow, "a2") ?? [])].sort(), ["a", "a2", "b", "b1"]);
  assert.deepEqual([...(neighbours(flow, "r") ?? [])].sort(), ["a", "b", "r"]);
  assert.deepEqual(messagesOf(MSGS, "a2"), [
    { dir: "out", peer: "b", count: 5, age: "hot" },
    { dir: "in", peer: "b1", count: 2, age: "warm" },
  ]);
});

// ---- 胶囊位置 ----

test("pills_avoid_each_other_on_crossing_curves", () => {
  // 两条线在同一个空隙里交叉：中点重合，第二个胶囊要沿自己的线挪开。
  const one = msgCurve({ x: 0, y: 0 }, "right", { x: 200, y: 40 }, "left", 0.3);
  const two = msgCurve({ x: 200, y: 0 }, "left", { x: 0, y: 40 }, "right", 0.3);
  const at = placePills(
    [
      { key: "one", curve: one, w: 24, h: 16 },
      { key: "two", curve: two, w: 24, h: 16 },
    ],
    [],
  );
  const [p, q] = [at.get("one"), at.get("two")];
  assert.ok(p && q);
  assert.deepEqual(p, curveAt(one, 0.5));
  assert.ok(PILL_TRIES.some((t) => Math.abs(curveAt(two, t).x - q.x) < 0.1 && Math.abs(curveAt(two, t).y - q.y) < 0.1), "胶囊不在自己的线上");
  const apart = Math.abs(p.x - q.x) >= 24 + 2 || Math.abs(p.y - q.y) >= 16 + 2;
  assert.ok(apart, `胶囊重叠：${JSON.stringify([p, q])}`);
});

test("pills_take_least_overlap_when_nowhere_is_free", () => {
  // 线太短、放不开：第二个胶囊仍要离第一个尽量远，不能叠在中点上。
  const one = msgCurve({ x: 0, y: 0 }, "right", { x: 100, y: 40 }, "left", 0.3);
  const two = msgCurve({ x: 100, y: 0 }, "left", { x: 0, y: 40 }, "right", 0.3);
  const at = placePills(
    [
      { key: "one", curve: one, w: 24, h: 16 },
      { key: "two", curve: two, w: 24, h: 16 },
    ],
    [],
  );
  assert.notDeepEqual(at.get("two"), at.get("one"));
});

test("pills_stay_on_their_curve_and_skip_nodes", () => {
  const c = msgCurve({ x: 0, y: 0 }, "right", { x: 200, y: 0 }, "left", 0.3);
  const node = { x: 90, y: -20, w: 20, h: 40 };
  const p = placePills([{ key: "k", curve: c, w: 24, h: 16 }], [node]).get("k");
  assert.ok(p);
  assert.ok(PILL_TRIES.some((t) => Math.abs(curveAt(c, t).x - p.x) < 0.1 && Math.abs(curveAt(c, t).y - p.y) < 0.1), "胶囊不在线上");
  assert.ok(p.x + 12 <= node.x || p.x - 12 >= node.x + node.w, "胶囊压在节点上");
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
});
