// 工作区模型：内容键唯一、「打开」按内容分流、每个标签页记自己的聚焦、关闭补位、模型差异决定谁该结束、
// 员工页以内容里的名字为准、WK1 的地址栏桥只留当前标签页。

import assert from "node:assert/strict";
import { test } from "node:test";
import {
  activate,
  close,
  closeSheet,
  closeTerminals,
  cycle,
  cycleTarget,
  focusPane,
  movePane,
  movePaneToSheet,
  moveSheet,
  sheetContent,
  shiftPane,
  canTakePane,
  tabStepTarget,
  MAX_PANES,
  MAX_SHEETS,
  rebind,
  setSplitRatio,
  type Content,
  contentKey,
  EMPTY_WORKSPACE,
  focused,
  isPageSheet,
  locate,
  open,
  placementOf,
  removedContents,
  staffIn,
  contents,
  type Workspace,
} from "./sheets.ts";
import { leaves as paneLeaves } from "./tree.ts";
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

test("a terminal's name is filled in but never dropped", () => {
  const named = replace(replace(EMPTY_WORKSPACE, term("t1")), term("t1", "alice-crew"));
  assert.deepEqual(focused(named)?.leaf.content, term("t1", "alice-crew"));
  // 实例退出后在岗列表里查不到，hash 换算出的 name 是 null：留着原来的。
  assert.deepEqual(focused(replace(named, term("t1")))?.leaf.content, term("t1", "alice-crew"));
  // 换成别的终端时照新的来。
  assert.deepEqual(focused(replace(named, term("t2")))?.leaf.content, term("t2"));
});

const openAt = (ws: Workspace, content: Content, where: "replace" | "right" | "down") => open(ws, { content, where });

test("opening to the right or below splits the focused pane and focuses the new one", () => {
  const one = replace(EMPTY_WORKSPACE, term("t1"));
  const two = openAt(one, term("t2"), "right");
  assert.equal(two.sheets.length, 1);
  assert.deepEqual(focused(two)?.leaf.content, term("t2"));
  const three = openAt(two, { kind: "flow" }, "down");
  const root = three.sheets[0]?.root;
  assert.equal(root?.type, "split");
  assert.deepEqual(focused(three)?.leaf.content, { kind: "flow" });
  // 已经开着的内容：只切过去，不再拆。
  const again = openAt(three, term("t1"), "right");
  assert.deepEqual(focused(again)?.leaf.content, term("t1"));
  assert.deepEqual(again.sheets[0]?.root, three.sheets[0]?.root);
});

test("a full sheet of 8 panes replaces instead of splitting", () => {
  let ws = replace(EMPTY_WORKSPACE, term("t0"));
  for (let i = 1; i < MAX_PANES; i++) ws = openAt(ws, term(`t${i}`), i % 2 === 0 ? "right" : "down");
  const ninth = openAt(ws, term("t9"), "right");
  const panes = ninth.sheets[0]?.root;
  assert.ok(panes !== undefined);
  assert.equal(contents(ninth).length, MAX_PANES);
  assert.deepEqual(focused(ninth)?.leaf.content, term("t9"));
});

test("clicking a pane focuses it and makes its sheet current", () => {
  const ws = openAt(replace(EMPTY_WORKSPACE, term("t1")), term("t2"), "right");
  const first = locate(ws, "term:t1")?.leaf.id ?? "";
  const clicked = focusPane(ws, first);
  assert.equal(focused(clicked)?.leaf.id, first);
  assert.equal(focusPane(clicked, first), clicked);
  assert.equal(focusPane(clicked, "nope"), clicked);
});

test("divider ratios are set through the model and clamped", () => {
  const ws = openAt(replace(EMPTY_WORKSPACE, term("t1")), term("t2"), "right");
  const sheet = ws.sheets[0];
  assert.ok(sheet !== undefined);
  const wide = setSplitRatio(ws, sheet.id, [], 0.99);
  const root = wide.sheets[0]?.root;
  assert.equal(root?.type === "split" ? root.ratio : null, 0.9);
  const min = setSplitRatio(ws, sheet.id, [], 0.2, 0.3);
  const r2 = min.sheets[0]?.root;
  assert.equal(r2?.type === "split" ? r2.ratio : null, 0.3);
});

test("whole pages stay open once you leave them (WK3), and switching back keeps them", () => {
  const ws = replace(replace(EMPTY_WORKSPACE, term("t1")), staff("alice"));
  assert.equal(ws.sheets.length, 2);
  // 切到终端标签页：员工标签页还在（WK3 起常驻，未保存检查只在换员工、关标签页两处问）。
  const back = replace(ws, term("t1"));
  assert.equal(back.sheets.length, 2);
  assert.deepEqual(staffIn(back), staff("alice"));
  assert.equal(back.active, ws.sheets[0]?.id);
  assert.deepEqual(removedContents(ws, back), []);
  // 切回员工标签页：还是同一个员工，不新建。
  assert.deepEqual(locate(back, "staff")?.leaf.content, staff("alice"));
});

test("opening in a new tab always adds a sheet, even with a split sheet to reuse", () => {
  const ws = replace(EMPTY_WORKSPACE, term("t1"));
  const two = open(ws, { content: term("t2"), where: "tab" });
  assert.equal(two.sheets.length, 2);
  assert.deepEqual(focused(two)?.leaf.content, term("t2"));
  // 第二个标签页只开了一个面板，没有把第一个标签页的聚焦面板换掉。
  assert.deepEqual(contents(two), [term("t1"), term("t2")]);
  // 已经开着的内容再点「新标签页打开」= 切过去，不新建。
  const again = open(open(two, { content: term("t3"), where: "tab" }), { content: term("t1"), where: "tab" });
  assert.equal(again.sheets.length, 3);
  assert.equal(again.active, two.sheets[0]?.id);
});

test("clicking a tab activates it and Ctrl+Tab walks the tab order and wraps", () => {
  let ws = replace(EMPTY_WORKSPACE, term("t1"));
  ws = open(ws, { content: term("t2"), where: "tab" });
  ws = open(ws, { content: { kind: "flow" }, where: "tab" });
  assert.equal(ws.sheets.length, 3);
  const [one, two, three] = ws.sheets;
  // 点第一个标签页：它成为当前标签页，焦点面板照它的。
  assert.equal(activate(ws, one?.id ?? "").active, one?.id);
  // 从第一个往后：第二、第三，再绕回第一；往前从第一个绕到最后一个。
  let next = activate(ws, one?.id ?? "");
  next = cycle(next, 1);
  assert.equal(next.active, two?.id);
  next = cycle(next, 1);
  assert.equal(next.active, three?.id);
  next = cycle(next, 1);
  assert.equal(next.active, one?.id);
  next = cycle(next, -1);
  assert.equal(next.active, three?.id);
  // 没有标签页时没有可换的，原样返回。
  assert.equal(cycle(EMPTY_WORKSPACE, 1), EMPTY_WORKSPACE);
});

test("closing a tab removes its panes and remembers which content is on its tab label", () => {
  const ws = open(replace(EMPTY_WORKSPACE, term("t1")), { content: { kind: "flow" }, where: "tab" });
  const first = ws.sheets[0]?.id ?? "";
  const closed = closeSheet(ws, first);
  assert.equal(closed.sheets.length, 1);
  assert.equal(closed.active, ws.sheets[1]?.id);
  assert.deepEqual(removedContents(ws, closed), [term("t1")]);
  const second = ws.sheets[1];
  assert.ok(second !== undefined);
  assert.deepEqual(sheetContent(second), { kind: "flow" });
});

test("restoring rebinds terminals by name and reports the ones that are gone", () => {
  let ws = replace(EMPTY_WORKSPACE, term("t1", "alice-crew"));
  ws = openAt(ws, term("t2", "bob-crew"), "right");
  ws = openAt(ws, term("t3", null), "down");
  const { ws: next, gone } = rebind(ws, [
    { address: "t1", name: "alice-crew", shell: false },
    { address: "t9", name: "bob-crew", shell: false },
  ]);
  assert.deepEqual(locate(next, "term:t9")?.leaf.content, term("t9", "bob-crew"));
  assert.equal(locate(next, "term:t2"), null);
  assert.deepEqual(gone, ["t3"]);
  // 同名的终端已经在别处开着：这一格关掉，不出现两份。
  const dup = rebind(openAt(ws, term("t9", null), "right"), [{ address: "t9", name: "bob-crew", shell: false }]);
  assert.equal(contents(dup.ws).filter((c) => c.kind === "term" && c.address === "t9").length, 1);
});

test("at most 12 sheets: a new one closes the least recently used", () => {
  let ws = EMPTY_WORKSPACE;
  // 用设置 / 员工以外的方式造满：每个分屏标签页都是新开的（手工造 12 个标签页）。
  for (let i = 0; i < MAX_SHEETS; i++) {
    ws = { ...ws, sheets: [...ws.sheets, { id: `s${100 + i}`, root: { type: "leaf", id: `p${200 + i}`, content: term(`t${i}`) }, focus: `p${200 + i}` }], recent: [`s${100 + i}`, ...ws.recent], active: `s${100 + i}`, seq: 400 };
  }
  const next = replace(ws, staff("alice"));
  assert.equal(next.sheets.length, MAX_SHEETS);
  assert.equal(locate(next, "term:t0"), null);
  assert.deepEqual(removedContents(ws, next), [term("t0")]);
});

test("a page-opened shell is matched by address only, never rebound by name", () => {
  // hc 重启后新开的 shell 又叫 shell-1：恢复出来的那一格不能接到它上面（关闭即结束，会把它结束掉）。
  let ws = replace(EMPTY_WORKSPACE, term("t5", "shell-1"));
  ws = openAt(ws, term("t6", "shell-2"), "right");
  const { ws: next, gone } = rebind(ws, [
    { address: "t40", name: "shell-1", shell: true },
    { address: "t6", name: "shell-2", shell: true },
  ]);
  assert.deepEqual(gone, ["t5"]);
  assert.deepEqual(locate(next, "term:t5")?.leaf.content, term("t5", "shell-1"));
  assert.equal(locate(next, "term:t40"), null);
  // 地址还在的 shell 照常留着。
  assert.deepEqual(locate(next, "term:t6")?.leaf.content, term("t6", "shell-2"));
});

test("cycleTarget has nowhere to go with a single tab, and names the neighbour otherwise", () => {
  const one = open(EMPTY_WORKSPACE, { content: { kind: "flow" }, where: "replace" });
  // 一个标签页时没有下一个：按键照样要吞（`keys/bindings.test.ts` 的 `swallowsCapture`），模型不该乱跳。
  assert.equal(cycleTarget(one, 1), null);
  assert.equal(cycle(one, 1), one);

  const two = open(one, { content: term("t1"), where: "tab" });
  const three = open(two, { content: term("t2"), where: "tab" });
  const [first, second, third] = three.sheets;
  assert.equal(three.active, third?.id);
  // 按标签栏顺序：到头绕回。
  assert.equal(cycleTarget(three, 1), first?.id);
  assert.equal(cycleTarget(three, -1), second?.id);
});

test("dragging a tab to another slot reorders the sheet list, and an out-of-range slot clamps", () => {
  let ws = open(EMPTY_WORKSPACE, { content: { kind: "flow" }, where: "replace" });
  ws = open(ws, { content: { kind: "staff", name: "alice" }, where: "replace" });
  ws = open(ws, { content: { kind: "settings", section: null }, where: "replace" });
  const ids = ws.sheets.map((sheet) => sheet.id);
  assert.equal(ids.length, 3);
  const [first, second, third] = ids;
  if (first === undefined || second === undefined || third === undefined) return;
  assert.deepEqual(moveSheet(ws, third, 0).sheets.map((sheet) => sheet.id), [third, first, second]);
  assert.equal(moveSheet(ws, first, 99).sheets.at(-1)?.id, first);
  assert.equal(moveSheet(ws, first, 0), ws);
  assert.equal(moveSheet(ws, "s99", 0), ws);
});

test("dragging a pane onto another pane's edge moves the content and leaves the pane ids unique", () => {
  let ws = open(EMPTY_WORKSPACE, { content: { kind: "term", address: "t1", name: "one" }, where: "replace" });
  ws = open(ws, { content: { kind: "term", address: "t2", name: "two" }, where: "right" });
  ws = open(ws, { content: { kind: "term", address: "t3", name: "three" }, where: "tab" });
  const target = ws.sheets[0];
  const other = ws.sheets[1];
  assert.equal(target !== undefined && other !== undefined, true);
  if (target === undefined || other === undefined) return;
  const source = locate(ws, "term:t3");
  assert.equal(source !== null, true);
  if (source === null) return;
  // 目标页的聚焦格是 `t2`（右分屏时聚焦新格）：把 `t3` 放到它左边，就是 t1 | (t3 | t2)。
  const moved = movePane(ws, source.leaf.id, target.id, target.focus, "left");
  assert.deepEqual(
    contents(moved).map((content) => (content.kind === "term" ? content.address : content.kind)),
    ["t1", "t3", "t2"],
  );
  assert.equal(moved.sheets.length, 1);
  assert.equal(moved.active, target.id);
  const leaves = moved.sheets.flatMap((sheet) => paneLeaves(sheet.root).map((leaf) => leaf.id));
  assert.equal(new Set(leaves).size, leaves.length);
  // 搬空的那一页关掉；搬到自己身上、目标页不存在：原样返回。
  assert.equal(moved.sheets.some((sheet) => sheet.id === other.id), false);
  assert.equal(movePane(ws, source.leaf.id, target.id, source.leaf.id, "left"), ws);
  assert.equal(movePane(ws, source.leaf.id, "s99", target.focus, "left"), ws);
});

test("dragging a pane inside its own sheet reorders the tree without changing ids", () => {
  let ws = open(EMPTY_WORKSPACE, { content: { kind: "term", address: "t1", name: "one" }, where: "replace" });
  ws = open(ws, { content: { kind: "term", address: "t2", name: "two" }, where: "right" });
  const sheet = ws.sheets[0];
  assert.equal(sheet !== undefined, true);
  if (sheet === undefined) return;
  const [left, right] = paneLeaves(sheet.root);
  assert.equal(left !== undefined && right !== undefined, true);
  if (left === undefined || right === undefined) return;
  const moved = movePane(ws, left.id, sheet.id, right.id, "down");
  const after = moved.sheets[0];
  assert.equal(after !== undefined, true);
  if (after === undefined) return;
  assert.deepEqual(paneLeaves(after.root).map((leaf) => leaf.id), [right.id, left.id]);
  assert.equal(movePane(ws, left.id, sheet.id, left.id, "down"), ws);
});

test("keyboard equivalents swap a pane with its neighbour and move it into the next tab", () => {
  let ws = open(EMPTY_WORKSPACE, { content: { kind: "term", address: "t1", name: "one" }, where: "replace" });
  ws = open(ws, { content: { kind: "term", address: "t2", name: "two" }, where: "right" });
  const sheet = ws.sheets[0];
  assert.equal(sheet !== undefined, true);
  if (sheet === undefined) return;
  const [left, right] = paneLeaves(sheet.root);
  if (left === undefined || right === undefined) return;
  const swapped = shiftPane(ws, right.id, "left");
  const afterSwap = swapped.sheets[0];
  if (afterSwap === undefined) return;
  assert.deepEqual(paneLeaves(afterSwap.root).map((leaf) => leaf.id), [right.id, left.id]);
  // 最左边再往左、最右边再往右：到头了，原样返回。
  assert.equal(shiftPane(swapped, right.id, "left"), swapped);
  assert.equal(shiftPane(swapped, left.id, "right"), swapped);
  const other = open(ws, { content: { kind: "flow" }, where: "tab" });
  const page = other.sheets[1];
  if (page === undefined) return;
  const moved = movePaneToSheet(other, left.id, page.id);
  assert.equal(moved.sheets.length, 2);
  assert.equal(moved.active, page.id);
  const tabs = moved.sheets.map((entry: { root: PaneNode<Content> }) => paneLeaves(entry.root).map((leaf) => leaf.content));
  assert.deepEqual(tabs[0]?.map((content) => (content.kind === "term" ? content.address : content.kind)), ["t2"]);
  assert.deepEqual(tabs[1]?.map((content) => (content.kind === "term" ? content.address : content.kind)), ["flow", "t1"]);
});

test("moving to the previous or next tab skips whole-page tabs and tabs that are already full", () => {
  let ws = open(EMPTY_WORKSPACE, { content: { kind: "term", address: "t1", name: "one" }, where: "replace" });
  const first = ws.sheets[0];
  if (first === undefined) return;
  ws = open(ws, { content: { kind: "staff", name: "alice" }, where: "replace" });
  const page = ws.sheets[1];
  ws = open(ws, { content: { kind: "flow" }, where: "tab" });
  const last = ws.sheets[2];
  if (page === undefined || last === undefined) return;
  const leaf = paneLeaves(first.root)[0];
  if (leaf === undefined) return;
  // 第一个标签页往后看：紧挨着的是员工页（整页，不能放面板），再往后才是协作图。
  assert.equal(tabStepTarget(ws, leaf.id, 1), last.id);
  assert.equal(tabStepTarget(ws, leaf.id, -1), null);
  const lastLeaf = paneLeaves(last.root)[0];
  if (lastLeaf === undefined) return;
  assert.equal(tabStepTarget(ws, lastLeaf.id, -1), first.id);
  // 目标页塞满 8 格就不再是候选。
  let full = ws;
  for (let i = 2; i <= 8; i += 1) full = open(full, { content: { kind: "term", address: `t${i}`, name: `t${i}` }, where: "right" });
  const filled = full.sheets[2];
  if (filled === undefined) return;
  assert.equal(paneLeaves(filled.root).length, 8);
  assert.equal(tabStepTarget(full, leaf.id, 1), null);
});

test("a pane dropped on or above/below its neighbour swaps too, so the keyboard can do every drag", () => {
  let ws = open(EMPTY_WORKSPACE, { content: { kind: "term", address: "t1", name: "one" }, where: "replace" });
  ws = open(ws, { content: { kind: "term", address: "t2", name: "two" }, where: "down" });
  const sheet = ws.sheets[0];
  if (sheet === undefined) return;
  const [top, bottom] = paneLeaves(sheet.root);
  if (top === undefined || bottom === undefined) return;
  const swapped = shiftPane(ws, bottom.id, "up");
  const after = swapped.sheets[0];
  if (after === undefined) return;
  assert.deepEqual(paneLeaves(after.root).map((leaf) => leaf.id), [bottom.id, top.id]);
  assert.equal(shiftPane(swapped, bottom.id, "up"), swapped);
  assert.equal(shiftPane(swapped, top.id, "down"), swapped);
});

test("a pane cannot be dragged onto a whole-page tab, and the workspace comes back untouched", () => {
  let ws = open(EMPTY_WORKSPACE, { content: { kind: "term", address: "t1", name: "one" }, where: "replace" });
  ws = open(ws, { content: { kind: "staff", name: "alice" }, where: "tab" });
  const [source, page] = ws.sheets;
  if (source === undefined || page === undefined) return;
  assert.equal(canTakePane(ws, page.id), false);
  assert.equal(isPageSheet(page), true);
  const leaf = paneLeaves(source.root)[0];
  if (leaf === undefined) return;
  assert.equal(movePane(ws, leaf.id, page.id, page.focus, "right"), ws);
  assert.equal(movePaneToSheet(ws, leaf.id, page.id), ws);
  assert.equal(moveSheet(ws, source.id, 1).sheets.length, 2);
});

test("a pane cannot be dragged into a tab that already holds eight panes", () => {
  let ws = open(EMPTY_WORKSPACE, { content: { kind: "term", address: "t1", name: "one" }, where: "replace" });
  let n = 1;
  for (let pane = 1; pane < MAX_PANES; pane++) {
    ws = open(ws, { content: { kind: "term", address: `t${++n}`, name: `s${n}` }, where: "right" });
  }
  const full = ws.sheets[0];
  if (full === undefined) return;
  assert.equal(paneLeaves(full.root).length, MAX_PANES);
  assert.equal(canTakePane(ws, full.id), false);
  ws = open(ws, { content: { kind: "term", address: "t9x", name: "nine" }, where: "tab" });
  const [packed, fresh] = ws.sheets;
  if (packed === undefined || fresh === undefined) return;
  const leaf = paneLeaves(fresh.root)[0];
  if (leaf === undefined) return;
  assert.equal(movePane(ws, leaf.id, packed.id, packed.focus, "right"), ws);
  assert.equal(movePaneToSheet(ws, leaf.id, packed.id), ws);
  assert.equal(tabStepTarget(ws, leaf.id, -1), null);
});
