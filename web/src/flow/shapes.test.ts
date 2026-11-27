// layoutFlow()（dagre 适配器）的单元测试（PLAN §4.16 验收）。
// 跑法：make web-test（node --experimental-strip-types --test 'web/src/flow/*.test.ts'）。

import assert from "node:assert/strict";
import { test } from "node:test";
import { layoutFlow, treeRoute, type FlowNode, type Shape } from "./model.ts";

const SIZE = { W: 216, H: 46 };

type N = Pick<FlowNode, "address" | "parent">;
const n = (address: string, parent: string | null = null): N => ({ address, parent });
// FlowGraph 的其余字段布局用不到；这里只给 nodes。
function lay(nodes: N[], layout: "tree" | "stages"): Shape {
  return layoutFlow({ nodes: nodes as FlowNode[] }, layout, SIZE);
}

function at(shape: Shape, key: string): { x: number; y: number } {
  const p = shape.pos.get(key);
  assert.ok(p, `${key} 没有位置`);
  return p;
}

function assertNoOverlap(shape: Shape, keys: string[]): void {
  for (let i = 0; i < keys.length; i++) {
    for (let j = i + 1; j < keys.length; j++) {
      const a = at(shape, keys[i] as string);
      const b = at(shape, keys[j] as string);
      const apart = a.x + shape.W <= b.x || b.x + shape.W <= a.x || a.y + shape.H <= b.y || b.y + shape.H <= a.y;
      assert.ok(apart, `${keys[i]} 和 ${keys[j]} 重叠`);
    }
  }
  for (let i = 0; i < shape.lanes.length; i++) {
    for (let j = i + 1; j < shape.lanes.length; j++) {
      const a = shape.lanes[i] as Shape["lanes"][number];
      const b = shape.lanes[j] as Shape["lanes"][number];
      const apart = a.x + a.w <= b.x || b.x + b.w <= a.x || a.y + a.h <= b.y || b.y + b.h <= a.y;
      assert.ok(apart, `泳道 ${a.key} 和 ${b.key} 重叠`);
    }
  }
  for (const k of keys) {
    const p = at(shape, k);
    assert.ok(p.x >= 0 && p.y >= 0 && p.x + shape.W <= shape.width && p.y + shape.H <= shape.height, `${k} 超出画布`);
  }
}

// root ─┬─ a ─┬─ a1
//       │     └─ a2
//       └─ b ─── b1
const TEAM = [n("root"), n("a", "root"), n("a1", "a"), n("a2", "a"), n("b", "root"), n("b1", "b")];

/** 45 个节点：一个根，下面每个节点挂 3 个子节点（同调研原型的极端规模）。 */
function big(): N[] {
  const out = [n("root")];
  for (let i = 1; i < 45; i++) out.push(n(`s${i}`, i === 1 ? "root" : (out[Math.floor((i - 1) / 3)] as N).address));
  return out;
}

test("tree_parent_left_of_children", () => {
  const shape = lay(TEAM, "tree");
  for (const node of TEAM) {
    if (node.parent === null) continue;
    assert.ok(at(shape, node.parent).x + SIZE.W < at(shape, node.address).x, `${node.parent} 应在 ${node.address} 左边`);
  }
  assert.equal(at(shape, "a1").x, at(shape, "b1").x, "同一层在同一列");
  assert.deepEqual(shape.lanes, []);
});

test("tree_same_input_same_output", () => {
  const a = lay(TEAM, "tree");
  const b = lay(TEAM, "tree");
  assert.deepEqual([...a.pos], [...b.pos]);
  assert.equal(a.width, b.width);
  assert.equal(a.height, b.height);
  const s1 = lay(TEAM, "stages");
  const s2 = lay(TEAM, "stages");
  assert.deepEqual([...s1.pos], [...s2.pos]);
  assert.deepEqual(s1.lanes, s2.lanes);
});

test("tree_unknown_parent_is_root", () => {
  // 父地址不在图上（例如组头已不在）：当根画，在最左一列。
  const shape = lay([n("x", "gone"), n("y", "x")], "tree");
  assert.equal(at(shape, "x").x, 0);
  assert.ok(at(shape, "x").x < at(shape, "y").x);
});

test("tree_no_overlap_with_45_nodes", () => {
  const nodes = big();
  const shape = lay(nodes, "tree");
  assertNoOverlap(shape, nodes.map((x) => x.address));
});

test("stages_one_lane_per_team", () => {
  const shape = lay(TEAM, "stages");
  assert.deepEqual(shape.lanes.map((l) => l.key).sort(), ["a", "b"]);
});

test("stages_lane_contains_its_members", () => {
  const shape = lay(TEAM, "stages");
  const lane = (key: string) => shape.lanes.find((l) => l.key === key);
  for (const [member, key] of [["a", "a"], ["a1", "a"], ["a2", "a"], ["b", "b"], ["b1", "b"]] as const) {
    const l = lane(key);
    const p = at(shape, member);
    assert.ok(l !== undefined);
    assert.ok(p.x >= l.x && p.y >= l.y && p.x + SIZE.W <= l.x + l.w && p.y + SIZE.H <= l.y + l.h, `${member} 不在泳道 ${key} 里`);
  }
  const root = at(shape, "root");
  for (const l of shape.lanes) {
    const inside = root.x >= l.x && root.x < l.x + l.w && root.y >= l.y && root.y < l.y + l.h;
    assert.ok(!inside, "根不在任何泳道里");
  }
});

test("stages_no_overlap_with_45_nodes", () => {
  const nodes = big();
  const shape = lay(nodes, "stages");
  assertNoOverlap(shape, nodes.map((x) => x.address));
});

/** 每条父子线的每一段都不进入两端以外的节点（留 1px 容差给连接点）。 */
function assertTreeLinesClear(shape: Shape, nodes: N[]): void {
  for (const c of nodes) {
    if (c.parent === null) continue;
    const route = treeRoute(shape, c.parent, c.address);
    assert.ok(route, `${c.parent}>${c.address} 没有路径`);
    for (let i = 1; i < route.length; i++) {
      const [p, q] = [route[i - 1] as { x: number; y: number }, route[i] as { x: number; y: number }];
      assert.ok(p.x === q.x || p.y === q.y, `${c.parent}>${c.address} 有斜线段`);
      for (const o of nodes) {
        if (o.address === c.address || o.address === c.parent) continue;
        const r = at(shape, o.address);
        const inside = Math.max(p.x, q.x) > r.x + 1 && Math.min(p.x, q.x) < r.x + shape.W - 1 && Math.max(p.y, q.y) > r.y + 1 && Math.min(p.y, q.y) < r.y + shape.H - 1;
        assert.ok(!inside, `${c.parent}>${c.address} 穿过 ${o.address}`);
      }
    }
  }
}

test("tree_lines_do_not_cross_nodes_with_45_nodes", () => {
  const nodes = big();
  assertTreeLinesClear(lay(nodes, "tree"), nodes);
});
