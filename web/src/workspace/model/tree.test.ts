import assert from "node:assert/strict";
import { test } from "node:test";
import { findLeaf, leaves, type PaneNode, removeLeaf, replaceContent } from "./tree.ts";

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
