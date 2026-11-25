// ported/shapes.ts 的单元测试（PLAN §4.16 验收）。新写的测试，不放进 ported/。
// 跑法：make web-test（node --experimental-strip-types --test 'web/src/flow/*.test.ts'）。

import assert from "node:assert/strict";
import { test } from "node:test";
import { COL_GAP, stages, tree, type Shape, type ShapeNode } from "./ported/shapes.ts";

const SIZE = { room: 1200, W: 180, H: 40 };

const n = (key: string, parent: string | null = null): ShapeNode => ({ key, parent });

function at(shape: Shape, key: string): { x: number; y: number } {
  const p = shape.pos.get(key);
  assert.ok(p, `${key} 没有位置`);
  return p;
}

// root ─┬─ a ─┬─ a1
//       │     └─ a2
//       └─ b ─── b1
const TEAM = [n("root"), n("a", "root"), n("a1", "a"), n("a2", "a"), n("b", "root"), n("b1", "b")];

test("tree_parent_left_of_children", () => {
  const shape = tree(TEAM, [], SIZE);
  for (const node of TEAM) {
    if (node.parent === null) continue;
    assert.ok(at(shape, node.parent).x < at(shape, node.key).x, `${node.parent} 应在 ${node.key} 左边`);
  }
});

test("tree_parent_centered_on_children", () => {
  const shape = tree(TEAM, [], SIZE);
  assert.equal(at(shape, "a").y, Math.round((at(shape, "a1").y + at(shape, "a2").y) / 2));
  assert.equal(at(shape, "b").y, at(shape, "b1").y);
  // 父节点对齐第一个和最后一个子节点的中点（子节点自身可能已被居中）：
  // 行号 a = (0 + 1) / 2，b = 2，root = (0.5 + 2) / 2 = 1.25。
  const row = at(shape, "a2").y - at(shape, "a1").y;
  assert.equal(at(shape, "root").y, Math.round(1.25 * row));
});

test("tree_same_input_same_output", () => {
  const one = tree(TEAM, [], SIZE);
  const two = tree(TEAM.map((x) => ({ ...x })), [], SIZE);
  assert.deepEqual([...one.pos.entries()], [...two.pos.entries()]);
  assert.equal(one.width, two.width);
  assert.equal(one.height, two.height);
});

test("stages_one_lane_per_team", () => {
  const shape = stages(TEAM, [], SIZE);
  const ys = (keys: string[]) => keys.map((k) => at(shape, k).y);
  const laneA = ys(["a1", "a2"]);
  const laneB = ys(["b1"]);
  // 两队的成员不交错：A 队整条泳道都在 B 队上面。
  assert.ok(Math.max(...laneA) < Math.min(...laneB), `泳道交错：A ${laneA}，B ${laneB}`);
  // 负责人居于自己泳道里。
  assert.ok(at(shape, "a").y >= Math.min(...laneA) && at(shape, "a").y <= Math.max(...laneA));
  assert.equal(at(shape, "b").y, at(shape, "b1").y);
  // 根在第 0 列，负责人在第 1 列。
  assert.equal(at(shape, "root").x, 0);
  assert.equal(at(shape, "a").x, at(shape, "b").x);
});

test("stages_child_right_of_parent", () => {
  const deep = [...TEAM, n("a1x", "a1"), n("a1y", "a1x")];
  const shape = stages(deep, [{ from: "a2", to: "a1" }], SIZE);
  for (const node of deep) {
    if (node.parent === null) continue;
    assert.ok(at(shape, node.parent).x < at(shape, node.key).x, `${node.parent} 应在 ${node.key} 左边`);
  }
});

test("stages_without_edges_one_member_column", () => {
  const team = [n("root"), n("lead", "root"), n("m1", "lead"), n("m2", "lead"), n("m3", "lead")];
  const shape = stages(team, [], SIZE);
  const xs = new Set(["m1", "m2", "m3"].map((k) => at(shape, k).x));
  assert.equal(xs.size, 1, "没有消息连线时成员应排成一列");
  assert.ok(at(shape, "lead").x < at(shape, "m1").x);
  assert.deepEqual(
    shape.marks.map((m) => m.text),
    ["lead", "team", "step 1"],
  );
});

test("stages_back_edge_is_loop_not_step", () => {
  const team = [n("root"), n("lead", "root"), n("m1", "lead"), n("m2", "lead")];
  const forward = stages(team, [{ from: "m1", to: "m2" }], SIZE);
  const loop = stages(team, [{ from: "m1", to: "m2" }, { from: "m2", to: "m1" }], SIZE);
  // m1 → m2 推进一列；m2 → m1 回头是环，不再推进。
  assert.ok(at(forward, "m1").x < at(forward, "m2").x);
  assert.equal(at(loop, "m1").x, at(forward, "m1").x);
  assert.equal(at(loop, "m2").x, at(forward, "m2").x);
  assert.equal(loop.marks.length, forward.marks.length);
});

test("tree_deep_narrow_columns_do_not_overlap", () => {
  // 1280×800 下 ui-designer 实测的数：room 944、W 216，深度 4 时 (944 - 216) / 4 = 182 < W。
  const size = { room: 944, W: 216, H: 40 };
  const chain = [n("r"), n("d1", "r"), n("d2", "d1"), n("d3", "d2"), n("d4", "d3"), n("d4b", "d3")];
  const shape = tree(chain, [], size);
  const xs = [...new Set(chain.map((node) => at(shape, node.key).x))].sort((a, b) => a - b);
  assert.equal(xs.length, 5, "深度 4 应有 5 列");
  for (let i = 1; i < xs.length; i++) {
    const gap = (xs[i] ?? 0) - (xs[i - 1] ?? 0) - size.W;
    assert.ok(gap >= COL_GAP, `第 ${i - 1}、${i} 列之间只剩 ${gap}px（列 x = ${xs}）`);
  }
  // 画布宽度跟着变宽（由 .flow-graph 横向滚动），而不是把节点压进 room。
  assert.ok(shape.width >= (xs[xs.length - 1] ?? 0) + size.W);
});
