// WK1 的工作区：一个标签页、一个面板；「打开」换掉聚焦面板的内容，内容键全工作区唯一。

import assert from "node:assert/strict";
import { test } from "node:test";
import {
  close,
  closeTerminals,
  type Content,
  contentKey,
  EMPTY_WORKSPACE,
  focused,
  follow,
  locate,
  open,
  placementOf,
  type Workspace,
} from "./sheets.ts";

const term = (address: string): Content => ({ kind: "term", address });
const replace = (ws: Workspace, content: Content) => open(ws, { content, where: "replace" });

test("content keys: one per terminal, one each for flow, staff and settings", () => {
  assert.equal(contentKey(term("t12")), "term:t12");
  assert.equal(contentKey({ kind: "flow" }), "flow");
  assert.equal(contentKey({ kind: "staff", name: "alice" }), "staff");
  assert.equal(contentKey({ kind: "settings", section: "terminal" }), "settings");
  assert.equal(placementOf("term"), "pane");
  assert.equal(placementOf("flow"), "pane");
  assert.equal(placementOf("staff"), "sheet");
  assert.equal(placementOf("settings"), "sheet");
});

test("opening into an empty workspace creates one sheet with one focused pane", () => {
  const ws = replace(EMPTY_WORKSPACE, term("t1"));
  assert.equal(ws.sheets.length, 1);
  assert.deepEqual(focused(ws)?.leaf.content, term("t1"));
  assert.equal(ws.active, ws.sheets[0]?.id);
});

test("opening something else replaces the focused pane's content and keeps its id", () => {
  const first = replace(EMPTY_WORKSPACE, term("t1"));
  const id = focused(first)?.leaf.id;
  const second = replace(first, term("t2"));
  assert.equal(second.sheets.length, 1);
  assert.equal(focused(second)?.leaf.id, id);
  assert.deepEqual(focused(second)?.leaf.content, term("t2"));
  assert.equal(locate(second, "term:t1"), null);
  const third = replace(second, { kind: "staff", name: "alice" });
  assert.equal(focused(third)?.leaf.id, id);
  assert.deepEqual(focused(third)?.leaf.content, { kind: "staff", name: "alice" });
});

test("opening content that is already open updates it in place (same key)", () => {
  const ws = replace(replace(EMPTY_WORKSPACE, { kind: "staff", name: "alice" }), { kind: "staff", name: "bob" });
  assert.equal(ws.sheets.length, 1);
  assert.deepEqual(focused(ws)?.leaf.content, { kind: "staff", name: "bob" });
});

test("closing the only pane empties the workspace", () => {
  const ws = replace(EMPTY_WORKSPACE, term("t1"));
  const leaf = focused(ws)?.leaf.id ?? "";
  const next = close(ws, leaf);
  assert.deepEqual(next.sheets, []);
  assert.equal(next.active, null);
  assert.equal(next.focus, null);
  assert.equal(close(ws, "nope"), ws);
});

test("ending terminals closes the panes that show them and nothing else", () => {
  const ws = replace(EMPTY_WORKSPACE, term("t1"));
  assert.equal(closeTerminals(ws, ["t9"]), ws);
  assert.deepEqual(closeTerminals(ws, ["t9", "t1"]).sheets, []);
  // 一个工作区里同一终端只开一次，所以重复的地址不会多关别的。
  const flow = replace(EMPTY_WORKSPACE, { kind: "flow" });
  assert.equal(closeTerminals(flow, ["t1"]), flow);
});

test("following the address bar: a hash opens its content, an empty hash closes the focused pane", () => {
  const ws = follow(follow(EMPTY_WORKSPACE, term("t1")), term("t2"));
  assert.equal(ws.sheets.length, 1);
  assert.deepEqual(focused(ws)?.leaf.content, term("t2"));
  assert.deepEqual(follow(ws, null).sheets, []);
  assert.equal(follow(EMPTY_WORKSPACE, null), EMPTY_WORKSPACE);
});
