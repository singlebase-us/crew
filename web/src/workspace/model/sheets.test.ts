// 工作区模型：内容键唯一、「打开」按内容分流、每个标签页记自己的聚焦、关闭补位、模型差异决定谁该结束、
// 员工页以内容里的名字为准、WK1 的地址栏桥只留当前标签页。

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
  isPageSheet,
  locate,
  open,
  placementOf,
  removedContents,
  staffIn,
  type Workspace,
} from "./sheets.ts";
import type { PaneNode } from "./tree.ts";

const term = (address: string, name: string | null = null): Content => ({ kind: "term", address, name });
const staff = (name: string): Content => ({ kind: "staff", name });
const replace = (ws: Workspace, content: Content) => open(ws, { content, where: "replace" });

test("content keys: one per terminal, one each for flow, staff and settings", () => {
  assert.equal(contentKey(term("t12")), "term:t12");
  assert.equal(contentKey(term("t12", "alice-crew")), "term:t12");
  assert.equal(contentKey({ kind: "flow" }), "flow");
  assert.equal(contentKey(staff("alice")), "staff");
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
  assert.deepEqual(ws.recent, [ws.active]);
});

test("a terminal replaces the focused pane of the split sheet and keeps the pane id", () => {
  const first = replace(EMPTY_WORKSPACE, term("t1"));
  const id = focused(first)?.leaf.id;
  const second = replace(first, term("t2", "bob-crew"));
  assert.equal(second.sheets.length, 1);
  assert.equal(focused(second)?.leaf.id, id);
  assert.deepEqual(focused(second)?.leaf.content, term("t2", "bob-crew"));
  assert.equal(locate(second, "term:t1"), null);
  // 协作图也是分屏内容：同一个面板。
  assert.equal(focused(replace(second, { kind: "flow" }))?.leaf.id, id);
});

test("whole-page content gets its own sheet; opening it again switches to that sheet", () => {
  const terms = replace(EMPTY_WORKSPACE, term("t1"));
  const withStaff = replace(terms, staff("alice"));
  assert.equal(withStaff.sheets.length, 2);
  const page = withStaff.sheets.find((sheet) => sheet.id === withStaff.active);
  assert.ok(page !== undefined && isPageSheet(page));
  assert.deepEqual(locate(withStaff, "term:t1")?.leaf.content, term("t1"));
  // 换员工：同一个员工标签页，内容换成新名字。
  const bob = replace(withStaff, staff("bob"));
  assert.equal(bob.sheets.length, 2);
  assert.equal(bob.active, withStaff.active);
  assert.deepEqual(focused(bob)?.leaf.content, staff("bob"));
});

test("a terminal opened from a page sheet goes to the most recently used split sheet", () => {
  const ws = replace(replace(replace(EMPTY_WORKSPACE, term("t1")), staff("alice")), { kind: "settings", section: null });
  const splitId = locate(ws, "term:t1")?.sheet.id;
  const next = replace(ws, term("t2"));
  assert.equal(next.active, splitId);
  assert.equal(next.sheets.length, 3);
  assert.deepEqual(focused(next)?.leaf.content, term("t2"));
  assert.deepEqual(next.recent[0], splitId);
});

test("each sheet remembers its own focused pane", () => {
  // 手工造一个两格的分屏标签页（拆分随阶段 B 进模型），焦点在右边那格。
  const root: PaneNode<Content> = {
    type: "split",
    dir: "r",
    ratio: 0.5,
    a: { type: "leaf", id: "p2", content: term("t1") },
    b: { type: "leaf", id: "p3", content: term("t2") },
  };
  const ws: Workspace = { sheets: [{ id: "s1", root, focus: "p3" }], active: "s1", recent: ["s1"], seq: 4 };
  const away = replace(ws, staff("alice"));
  assert.notEqual(away.active, "s1");
  // 回到终端：标签页 s1 的焦点还是 p3，打开的是 p3 里的 t2 本身。
  const back = replace(away, term("t2"));
  assert.equal(back.active, "s1");
  assert.equal(focused(back)?.leaf.id, "p3");
  // 开一个没开着的终端：换掉的是 s1 记住的聚焦面板 p3，不是第一格。
  const other = replace(away, term("t9"));
  assert.equal(focused(other)?.leaf.id, "p3");
  assert.deepEqual(locate(other, "term:t1")?.leaf.id, "p2");
});

test("closing a pane lets its sibling take over the sheet's focus; an empty sheet hands over to the last used one", () => {
  const root: PaneNode<Content> = {
    type: "split",
    dir: "c",
    ratio: 0.5,
    a: { type: "leaf", id: "p2", content: term("t1") },
    b: { type: "leaf", id: "p3", content: term("t2") },
  };
  const ws: Workspace = { sheets: [{ id: "s1", root, focus: "p3" }], active: "s1", recent: ["s1"], seq: 4 };
  const one = close(ws, "p3");
  assert.equal(focused(one)?.leaf.id, "p2");
  const withStaff = replace(one, staff("alice"));
  const staffLeaf = focused(withStaff)?.leaf.id ?? "";
  const back = close(withStaff, staffLeaf);
  assert.equal(back.active, "s1");
  assert.deepEqual(close(back, "p2").sheets, []);
  assert.equal(close(back, "p2").active, null);
  assert.equal(close(ws, "nope"), ws);
});

test("removedContents lists what left the model, which is what the workspace disposes", () => {
  const a = replace(EMPTY_WORKSPACE, term("t1"));
  const b = replace(a, term("t2"));
  assert.deepEqual(removedContents(a, b), [term("t1")]);
  assert.deepEqual(removedContents(b, b), []);
  // 内容键相同、名字补上了：不是「离开」，不结束。
  assert.deepEqual(removedContents(b, replace(b, term("t2", "bob-crew"))), []);
  const c = replace(b, staff("alice"));
  assert.deepEqual(removedContents(b, c), []);
  assert.deepEqual(removedContents(c, close(c, locate(c, "term:t2")?.leaf.id ?? "")), [term("t2")]);
});

test("the staff page is whichever staff content is in the workspace, not the address bar", () => {
  assert.equal(staffIn(EMPTY_WORKSPACE), null);
  const ws = replace(replace(EMPTY_WORKSPACE, staff("alice")), term("t1"));
  // 焦点在终端上，员工页仍是 alice。
  assert.deepEqual(focused(ws)?.leaf.content, term("t1"));
  assert.deepEqual(staffIn(ws), staff("alice"));
});

test("ending terminals closes the panes that show them and nothing else", () => {
  const ws = replace(EMPTY_WORKSPACE, term("t1"));
  assert.equal(closeTerminals(ws, ["t9"]), ws);
  assert.deepEqual(closeTerminals(ws, ["t9", "t1"]).sheets, []);
  const flow = replace(EMPTY_WORKSPACE, { kind: "flow" });
  assert.equal(closeTerminals(flow, ["t1"]), flow);
});

test("following the address bar keeps only the current sheet, so leaving a terminal ends it", () => {
  const ws = follow(follow(EMPTY_WORKSPACE, term("t1")), term("t2"));
  assert.equal(ws.sheets.length, 1);
  assert.deepEqual(focused(ws)?.leaf.content, term("t2"));
  const toStaff = follow(ws, staff("alice"));
  assert.equal(toStaff.sheets.length, 1);
  assert.deepEqual(removedContents(ws, toStaff), [term("t2")]);
  assert.deepEqual(follow(toStaff, null).sheets, []);
  assert.equal(follow(EMPTY_WORKSPACE, null), EMPTY_WORKSPACE);
});

test("a terminal's name is filled in but never dropped", () => {
  const named = replace(replace(EMPTY_WORKSPACE, term("t1")), term("t1", "alice-crew"));
  assert.deepEqual(focused(named)?.leaf.content, term("t1", "alice-crew"));
  // 实例退出后在岗列表里查不到，hash 换算出的 name 是 null：留着原来的。
  assert.deepEqual(focused(replace(named, term("t1")))?.leaf.content, term("t1", "alice-crew"));
  // 换成别的终端时照新的来。
  assert.deepEqual(focused(replace(named, term("t2")))?.leaf.content, term("t2"));
});
