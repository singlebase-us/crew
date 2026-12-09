// layoutFlow()（dagre 适配器）的单元测试（PLAN §4.16 验收）。
// 跑法：make web-test（node --experimental-strip-types --test 'web/src/flow/*.test.ts'）。

import assert from "node:assert/strict";
import { test } from "node:test";
import { layoutFlow, sCurve, type FlowNode, type Shape } from "./model.ts";

const SIZE = { W: 216, H: 46 };

type N = Pick<FlowNode, "address" | "parent">;
const n = (address: string, parent: string | null = null): N => ({ address, parent });
// FlowGraph 的其余字段布局用不到；这里只给 nodes。
function lay(nodes: N[], layout: "tree"): Shape {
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
});

test("tree_same_input_same_output", () => {
  const a = lay(TEAM, "tree");
  const b = lay(TEAM, "tree");
  assert.deepEqual([...a.pos], [...b.pos]);
  assert.equal(a.width, b.width);
  assert.equal(a.height, b.height);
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

/**
 * 每条父子曲线（父节点右侧中点 → 子节点左侧中点，同画布的 `sCurve`）都不进入两端以外的节点：在曲线上取 64 个点，
 * 留 1px 容差给端口。
 */
function assertTreeLinesClear(shape: Shape, nodes: N[]): void {
  for (const c of nodes) {
    if (c.parent === null) continue;
    const a = at(shape, c.parent);
    const b = at(shape, c.address);
    const nums = (sCurve({ x: a.x + shape.W, y: a.y + shape.H / 2 }, { x: b.x, y: b.y + shape.H / 2 }).match(/-?[\d.]+/gu) ?? []).map(Number);
    const [x0, y0, x1, y1, x2, y2, x3, y3] = nums as [number, number, number, number, number, number, number, number];
    for (let i = 0; i <= 64; i++) {
      const t = i / 64;
      const u = 1 - t;
      const x = u * u * u * x0 + 3 * u * u * t * x1 + 3 * u * t * t * x2 + t * t * t * x3;
      const y = u * u * u * y0 + 3 * u * u * t * y1 + 3 * u * t * t * y2 + t * t * t * y3;
      for (const o of nodes) {
        if (o.address === c.address || o.address === c.parent) continue;
        const r = at(shape, o.address);
        const inside = x > r.x + 1 && x < r.x + shape.W - 1 && y > r.y + 1 && y < r.y + shape.H - 1;
        assert.ok(!inside, `${c.parent}>${c.address} 穿过 ${o.address}`);
      }
    }
  }
}

test("tree_lines_do_not_cross_nodes_with_45_nodes", () => {
  const nodes = big();
  assertTreeLinesClear(lay(nodes, "tree"), nodes);
});
