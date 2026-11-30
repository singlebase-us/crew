import assert from "node:assert/strict";
import { test } from "node:test";
import {
  clampRatio,
  findLeaf,
  leaves,
  neighbor,
  type PaneNode,
  rects,
  removeLeaf,
  removeLeafWithHeir,
  replaceContent,
  setRatio,
  splitLeaf,
  splits,
} from "./tree.ts";

const leaf = (id: string) => ({ type: "leaf" as const, id, content: id.toUpperCase() });
// a | (b / c)
const tree: PaneNode<string> = {
  type: "split",
  dir: "r",
  ratio: 0.5,
  a: leaf("a"),
  b: { type: "split", dir: "c", ratio: 0.3, a: leaf("b"), b: leaf("c") },
};

test("leaves are listed left to right, top to bottom", () => {
  assert.deepEqual(leaves(tree).map((entry) => entry.id), ["a", "b", "c"]);
  assert.equal(findLeaf(tree, "c")?.content, "C");
  assert.equal(findLeaf(tree, "x"), null);
});

test("replacing content keeps the leaf id and leaves untouched branches shared", () => {
  const next = replaceContent(tree, "b", "B2");
  assert.equal(findLeaf(next, "b")?.content, "B2");
  assert.equal(findLeaf(next, "b")?.id, "b");
  assert.equal(next.type === "split" && tree.type === "split" && next.a === tree.a, true);
  assert.equal(replaceContent(tree, "x", "nope"), tree);
});

test("removing a leaf lets its sibling take the parent's place", () => {
  const next = removeLeaf(tree, "b");
  assert.deepEqual(next, { type: "split", dir: "r", ratio: 0.5, a: leaf("a"), b: leaf("c") });
  assert.deepEqual(removeLeaf(tree, "a"), (tree as { b: PaneNode<string> }).b);
  assert.equal(removeLeaf(leaf("a"), "a"), null);
  assert.equal(removeLeaf(tree, "x"), tree);
});

test("the heir of a closed pane is the first pane of the sibling that takes its place", () => {
  // a | (b / (c | d))：关掉最深的 d，焦点给 c，而不是整页第一格 a。
  const deep: PaneNode<string> = {
    type: "split",
    dir: "r",
    ratio: 0.5,
    a: leaf("a"),
    b: { type: "split", dir: "c", ratio: 0.5, a: leaf("b"), b: { type: "split", dir: "r", ratio: 0.5, a: leaf("c"), b: leaf("d") } },
  };
  assert.equal(removeLeafWithHeir(deep, "d").heir, "c");
  assert.equal(removeLeafWithHeir(deep, "b").heir, "c");
  assert.equal(removeLeafWithHeir(deep, "a").heir, "b");
  assert.deepEqual(removeLeafWithHeir(deep, "d").root, removeLeaf(deep, "d"));
  assert.deepEqual(removeLeafWithHeir(deep, "x"), { root: deep, heir: null });
  assert.deepEqual(removeLeafWithHeir(leaf("a"), "a"), { root: null, heir: null });
});

test("splitting a pane puts the new pane to the right or below, half and half", () => {
  const right = splitLeaf(leaf("a"), "a", "r", leaf("b"));
  assert.deepEqual(right, { type: "split", dir: "r", ratio: 0.5, a: leaf("a"), b: leaf("b") });
  const down = splitLeaf(right, "b", "c", leaf("c"));
  assert.deepEqual(leaves(down).map((entry) => entry.id), ["a", "b", "c"]);
  assert.equal(splitLeaf(right, "x", "r", leaf("z")), right);
});

test("ratios are clamped to 0.1-0.9 and to the minimum the view asks for", () => {
  assert.equal(clampRatio(0.05), 0.1);
  assert.equal(clampRatio(0.95), 0.9);
  assert.equal(clampRatio(0.3, 0.35), 0.35);
  assert.equal(clampRatio(0.8, 0.35), 0.65);
  assert.equal(clampRatio(0.2, 0.6), 0.5);
  assert.equal(clampRatio(Number.NaN), 0.5);
  const next = setRatio(tree, ["b"], 0.95);
  assert.equal(next.type === "split" && next.b.type === "split" ? next.b.ratio : null, 0.9);
  assert.equal(setRatio(tree, ["a"], 0.3), tree);
});

test("pane rectangles tile the whole sheet", () => {
  const all = rects(tree);
  const area = all.reduce((sum, { rect }) => sum + rect.w * rect.h, 0);
  assert.ok(Math.abs(area - 1) < 1e-9);
  assert.deepEqual(
    all.map(({ id, rect }) => [id, rect.x, rect.y, rect.w, Number(rect.h.toFixed(3))]),
    [
      ["a", 0, 0, 0.5, 1],
      ["b", 0.5, 0, 0.5, 0.3],
      ["c", 0.5, 0.3, 0.5, 0.7],
    ],
  );
  assert.deepEqual(splits(tree).map((entry) => [entry.path.join(""), entry.dir, entry.ratio]), [
    ["", "r", 0.5],
    ["b", "c", 0.3],
  ]);
});

test("neighbours are found by the edge they share", () => {
  assert.equal(neighbor(tree, "a", "right"), "c");
  assert.equal(neighbor(tree, "b", "left"), "a");
  assert.equal(neighbor(tree, "b", "down"), "c");
  assert.equal(neighbor(tree, "c", "up"), "b");
  assert.equal(neighbor(tree, "a", "left"), null);
  assert.equal(neighbor(tree, "a", "up"), null);
});
