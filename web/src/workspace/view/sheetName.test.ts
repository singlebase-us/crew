import assert from "node:assert/strict";
import { test } from "node:test";
import type { Content, Sheet } from "../model/sheets.ts";
import type { Leaf, PaneNode } from "../model/tree.ts";
import { sheetName } from "./sheetName.ts";

const leaf = (id: string, content: Content): Leaf<Content> => ({ type: "leaf", id, content });
const term = (address: string): Content => ({ kind: "term", address, name: null });
const label = (content: Content) => (content.kind === "term" ? `name-${content.address}` : content.kind);

test("a split tab is named after its top-left pane with +n", () => {
  // 左右分：左边又上下分。左上是 t1；聚焦的是右边的 t3——名字不跟着聚焦走。
  const root: PaneNode<Content> = {
    type: "split",
    dir: "r",
    ratio: 0.5,
    a: { type: "split", dir: "c", ratio: 0.5, a: leaf("p1", term("t1")), b: leaf("p2", term("t2")) },
    b: leaf("p3", term("t3")),
  };
  const sheet: Sheet = { id: "s1", root, focus: "p3", title: null, pinned: false, preview: false };
  assert.equal(sheetName(sheet, label), "name-t1 +2");
  assert.equal(sheetName({ ...sheet, focus: "p2" }, label), "name-t1 +2");
  // 只有一格：没有「+n」。
  assert.equal(sheetName({ id: "s2", root: leaf("p9", { kind: "flow" }), focus: "p9", title: null, pinned: false, preview: false }, label), "flow");
});

test("a custom name wins over the automatic one and drops the +n", () => {
  const root: PaneNode<Content> = {
    type: "split",
    dir: "r",
    ratio: 0.5,
    a: { type: "split", dir: "c", ratio: 0.5, a: leaf("p1", term("t1")), b: leaf("p2", term("t2")) },
    b: leaf("p3", term("t3")),
  };
  const sheet: Sheet = { id: "s1", root, focus: "p3", title: "构建", pinned: false, preview: false };
  assert.equal(sheetName(sheet, label), "构建");
});
