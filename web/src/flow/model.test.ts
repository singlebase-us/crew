// model.ts 的单元测试（PLAN §4.16 验收）。
// 跑法：make web-test（node --experimental-strip-types --test 'web/src/flow/*.test.ts'）。

import assert from "node:assert/strict";
import { test } from "node:test";
import type { FlowActivityReply, FlowGraphNode, FlowGraphReply } from "../api/types";
import { HOT_MS, WARM_MS, buildFlow, edgeAge, litPath, normalizeStatus, sortByStatus, type Status } from "./model.ts";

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
