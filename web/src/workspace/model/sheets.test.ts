// 工作区模型：内容键唯一、「打开」按内容分流、每个标签页记自己的聚焦、关闭补位、模型差异决定谁该结束、
// 员工页以内容里的名字为准、WK1 的地址栏桥只留当前标签页。

import assert from "node:assert/strict";
import { test } from "node:test";
import {
  activate,
  cleanTitle,
  commitPreview,
  previewSheet,
  close,
  closeSheet,
  neighborAfterClose,
  closeTerminals,
  cycle,
  cycleTarget,
  focusPane,
  movePane,
  movePaneToSheet,
  moveSheet,
  sheetContent,
  renameSheet,
  canCloseSheet,
  canMoveSheet,
  closeTarget,
  pinnedCount,
  setPinned,
  sheetsToClose,
  TAB_TITLE_MAX,
  shiftPane,
  canTakePane,
  tabStepTarget,
  MAX_PANES,
  STORED_SHEETS,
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
  contents,
  activeTerminals,
  type Sheet,
  type Workspace,
} from "./sheets.ts";
import { leaves as paneLeaves } from "./tree.ts";
import type { PaneNode } from "./tree.ts";

const term = (address: string, name: string | null = null): Content => ({ kind: "term", address, name });
const staff = (name: string): Content => ({ kind: "staff", name });
const openTab = (ws: Workspace, content: Content) => open(ws, { content, where: "tab" });

test("content keys: one per terminal and per staff member, one each for flow and settings", () => {
  assert.equal(contentKey(term("t12")), "term:t12");
  assert.equal(contentKey(term("t12", "alice-crew")), "term:t12");
  assert.equal(contentKey({ kind: "flow" }), "flow");
  assert.equal(contentKey(staff("alice")), "staff:alice");
  assert.equal(contentKey({ kind: "settings", section: "terminal" }), "settings");
  assert.equal(placementOf("term"), "pane");
  assert.equal(placementOf("flow"), "pane");
  assert.equal(placementOf("staff"), "sheet");
  assert.equal(placementOf("settings"), "sheet");
});

test("opening into an empty workspace creates one sheet with one focused pane", () => {
  const ws = openTab(EMPTY_WORKSPACE, term("t1"));
  assert.equal(ws.sheets.length, 1);
  assert.deepEqual(focused(ws)?.leaf.content, term("t1"));
  assert.equal(ws.active, ws.sheets[0]?.id);
  assert.deepEqual(ws.recent, [ws.active]);
});

test("opening content that is open nowhere adds a tab and never replaces a pane", () => {
  // 交互模型 v2 O1：点左栏的实例 / 协作图节点 / 地址栏 hash，没开着就新开一个只有它的标签页，已有的格子都不动。
  const first = openTab(EMPTY_WORKSPACE, term("t1"));
  const id = focused(first)?.leaf.id;
  const second = openTab(first, term("t2", "bob-crew"));
  assert.equal(second.sheets.length, 2);
  assert.notEqual(focused(second)?.leaf.id, id);
  assert.deepEqual(focused(second)?.leaf.content, term("t2", "bob-crew"));
  assert.deepEqual(locate(second, "term:t1")?.leaf, { type: "leaf", id, content: term("t1") });
  // 协作图同样新开，不换掉聚焦着的 t2。
  const third = openTab(second, { kind: "flow" });
  assert.equal(third.sheets.length, 3);
  assert.deepEqual(contents(third), [term("t1"), term("t2", "bob-crew"), { kind: "flow" }]);
});

test("opening content open in a split focuses that pane on its tab", () => {
  // t1 | t2 在第一个标签页里（聚焦 t2），当前在另一个标签页上；再点 t1：切回第一页并聚焦 t1，不新开、不搬。
  let ws = openAt(openTab(EMPTY_WORKSPACE, term("t1")), term("t2"), "right");
  const split = ws.active;
  ws = openTab(ws, { kind: "flow" });
  assert.notEqual(ws.active, split);
  const back = openTab(ws, term("t1"));
  assert.equal(back.active, split);
  assert.deepEqual(focused(back)?.leaf.content, term("t1"));
  assert.equal(back.sheets.length, ws.sheets.length);
  assert.deepEqual(back.sheets.find((sheet) => sheet.id === split)?.root, ws.sheets.find((sheet) => sheet.id === split)?.root);
});


test("whole-page content gets its own sheet; opening it again switches to that sheet", () => {
  const terms = openTab(EMPTY_WORKSPACE, term("t1"));
  const withStaff = openTab(terms, staff("alice"));
  assert.equal(withStaff.sheets.length, 2);
  const page = withStaff.sheets.find((sheet) => sheet.id === withStaff.active);
  assert.ok(page !== undefined && isPageSheet(page));
  assert.deepEqual(locate(withStaff, "term:t1")?.leaf.content, term("t1"));
  // 再开同一个员工：切到那个标签页，不新建。
  const again = openTab(openTab(withStaff, term("t1")), staff("alice"));
  assert.equal(again.sheets.length, 2);
  assert.equal(again.active, withStaff.active);
});

test("a terminal opened from a page sheet gets a tab of its own", () => {
  // v1 会塞进「最近用过的分屏标签页」并换掉那里的聚焦格（落点看不见，架构师报告 §3 C2）；v2 一律新开（O1）。
  const ws = openTab(openTab(openTab(EMPTY_WORKSPACE, term("t1")), staff("alice")), { kind: "settings", section: null });
  const next = openTab(ws, term("t2"));
  assert.equal(next.sheets.length, 4);
  assert.deepEqual(focused(next)?.leaf.content, term("t2"));
  assert.deepEqual(locate(next, "term:t1")?.leaf.content, term("t1"));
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
  const ws: Workspace = { sheets: [{ id: "s1", root, focus: "p3", title: null, pinned: false, preview: false }], active: "s1", recent: ["s1"], seq: 4 };
  const away = openTab(ws, staff("alice"));
  assert.notEqual(away.active, "s1");
  // 回到终端：标签页 s1 的焦点还是 p3，打开的是 p3 里的 t2 本身。
  const back = openTab(away, term("t2"));
  assert.equal(back.active, "s1");
  assert.equal(focused(back)?.leaf.id, "p3");
  // 开一个没开着的终端：新开标签页，s1 的两格和它记住的焦点都不动。
  const other = openTab(away, term("t9"));
  assert.notEqual(other.active, "s1");
  assert.equal(other.sheets.find((sheet) => sheet.id === "s1")?.focus, "p3");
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
  const ws: Workspace = { sheets: [{ id: "s1", root, focus: "p3", title: null, pinned: false, preview: false }], active: "s1", recent: ["s1"], seq: 4 };
  const one = close(ws, "p3");
  assert.equal(focused(one)?.leaf.id, "p2");
  const withStaff = openTab(one, staff("alice"));
  const staffLeaf = focused(withStaff)?.leaf.id ?? "";
  const back = close(withStaff, staffLeaf);
  assert.equal(back.active, "s1");
  assert.deepEqual(close(back, "p2").sheets, []);
  assert.equal(close(back, "p2").active, null);
  assert.equal(close(ws, "nope"), ws);
});

test("removedContents lists what left the model, which is what the workspace disposes", () => {
  const a = openTab(EMPTY_WORKSPACE, term("t1"));
  const b = openTab(a, term("t2"));
  // 打开不替换：t1 还在。
  assert.deepEqual(removedContents(a, b), []);
  assert.deepEqual(removedContents(b, close(b, locate(b, "term:t1")?.leaf.id ?? "")), [term("t1")]);
  assert.deepEqual(removedContents(b, b), []);
  // 内容键相同、名字补上了：不是「离开」，不结束。
  assert.deepEqual(removedContents(b, openTab(b, term("t2", "bob-crew"))), []);
  const c = openTab(b, staff("alice"));
  assert.deepEqual(removedContents(b, c), []);
  assert.deepEqual(removedContents(c, close(c, locate(c, "term:t2")?.leaf.id ?? "")), [term("t2")]);
});

test("each staff member gets their own tab and reopening one jumps to it", () => {
  // 交互模型 v2 O2：员工页每个员工一个（内容键 `staff:<名字>`）；v1 里点 bob 会把 alice 换掉（架构师报告 §3 C3）。
  let ws = openTab(EMPTY_WORKSPACE, staff("alice"));
  const alice = ws.active;
  ws = openTab(ws, staff("bob"));
  assert.equal(ws.sheets.length, 2);
  assert.deepEqual(contents(ws), [staff("alice"), staff("bob")]);
  ws = openTab(ws, term("t1"));
  const back = openTab(ws, staff("alice"));
  assert.equal(back.active, alice);
  assert.equal(back.sheets.length, 3);
  assert.deepEqual(locate(back, "staff:bob")?.leaf.content, staff("bob"));
  // 员工页是整页内容：要求「向右打开」也照样是自己的标签页。
  const right = open(back, { content: staff("carol"), where: "right" });
  assert.equal(right.sheets.length, 4);
});

test("ending terminals closes the panes that show them and nothing else", () => {
  const ws = openTab(EMPTY_WORKSPACE, term("t1"));
  assert.equal(closeTerminals(ws, ["t9"]), ws);
  assert.deepEqual(closeTerminals(ws, ["t9", "t1"]).sheets, []);
  const flow = openTab(EMPTY_WORKSPACE, { kind: "flow" });
  assert.equal(closeTerminals(flow, ["t1"]), flow);
});

test("a terminal's name is filled in but never dropped", () => {
  const named = openTab(openTab(EMPTY_WORKSPACE, term("t1")), term("t1", "alice-crew"));
  assert.deepEqual(focused(named)?.leaf.content, term("t1", "alice-crew"));
  // 实例退出后在岗列表里查不到，hash 换算出的 name 是 null：留着原来的。
  assert.deepEqual(focused(openTab(named, term("t1")))?.leaf.content, term("t1", "alice-crew"));
  // 换成别的终端时照新的来。
  assert.deepEqual(focused(openTab(named, term("t2")))?.leaf.content, term("t2"));
});

const openAt = (ws: Workspace, content: Content, where: "tab" | "right" | "down") => open(ws, { content, where });

test("opening to the right or below splits the focused pane and focuses the new one", () => {
  const one = openTab(EMPTY_WORKSPACE, term("t1"));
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

test("a full sheet of 8 panes opens a new tab instead of splitting or replacing", () => {
  let ws = openTab(EMPTY_WORKSPACE, term("t0"));
  for (let i = 1; i < MAX_PANES; i++) ws = openAt(ws, term(`t${i}`), i % 2 === 0 ? "right" : "down");
  const ninth = openAt(ws, term("t9"), "right");
  assert.equal(ninth.sheets.length, 2);
  assert.equal(contents(ninth).length, MAX_PANES + 1);
  assert.deepEqual(focused(ninth)?.leaf.content, term("t9"));
});

test("opening beside a pane jumps when the content is already open", () => {
  // O6：右键「向右 / 向下打开」、拖到格子边上——已经开着就跳过去，不复制（两个 viewer 抢 hc 尺寸）、不搬。
  let ws = openTab(EMPTY_WORKSPACE, term("t1"));
  ws = openTab(ws, term("t2"));
  const before = ws.sheets;
  const jumped = openAt(ws, term("t1"), "right");
  assert.equal(jumped.active, before[0]?.id);
  assert.deepEqual(focused(jumped)?.leaf.content, term("t1"));
  assert.deepEqual(jumped.sheets, before);
  // 拖到某一格上（`at`）也一样。
  const dragged = open(ws, { content: term("t1"), where: "down", at: locate(ws, "term:t2")?.leaf.id ?? "" });
  assert.deepEqual(dragged.sheets, before);
  // 没开着：照位置拆一格。
  const split = openAt(ws, term("t3"), "down");
  assert.equal(split.sheets.length, 2);
  assert.equal(split.sheets[1]?.root.type, "split");
});

const openBeside = (ws: Workspace, content: Content, where: "right" | "down") => open(ws, { content, where, move: true });

// 控件 `root` 必须是分屏节点，否则测试直接报错（不是用 assert 把后面的断言变得无法检查）。
const splitOf = (ws: Workspace) => {
  const root = ws.sheets[0]?.root;
  if (root === undefined || root.type !== "split") throw new Error("expected a split root");
  return root;
};

test("opening an open terminal to the right moves it beside the focused pane", () => {
  // 用户 2026-12-03：焦点在 A，右键 B「向右分屏打开」要在 A 的标签页里、A 的右侧拆出 B，而不是把焦点跳过去。
  let ws = openTab(EMPTY_WORKSPACE, term("a"));
  const aSheet = ws.active;
  const aLeaf = focused(ws)?.leaf.id;
  ws = openTab(ws, term("b"));
  assert.equal(ws.sheets.length, 2);
  // 用户切回 A 的标签页（焦点在 A），这时才右键 B。
  ws = activate(ws, aSheet ?? "");
  const moved = openBeside(ws, term("b", "bob-crew"), "right");
  // 搬空的那一页关掉，A 的标签页还是当前页。
  assert.equal(moved.sheets.length, 1);
  assert.equal(moved.active, aSheet);
  assert.deepEqual(moved.recent, [aSheet]);
  // 焦点落在右侧新分屏里的 B（名字按新版本补上）。
  assert.deepEqual(focused(moved)?.leaf.content, term("b", "bob-crew"));
  const root = splitOf(moved);
  assert.deepEqual(root.a, { type: "leaf", id: aLeaf, content: term("a") });
  assert.deepEqual(root.b, { type: "leaf", id: focused(moved)?.leaf.id, content: term("b", "bob-crew") });
});

test("moving a pane out of a split sheet keeps that sheet's other panes", () => {
  // B 自己那页还有别的格子：搬走 B、留下原来那页（焦点换到剩下的那格），不关页。
  let ws = openTab(EMPTY_WORKSPACE, term("a"));
  const aSheet = ws.active;
  ws = openTab(ws, term("b"));
  const bSheet = ws.active;
  ws = openAt(ws, term("c"), "right");
  ws = focusPane(ws, locate(ws, "term:a")?.leaf.id ?? "");
  const moved = openBeside(ws, term("b"), "right");
  assert.equal(moved.sheets.length, 2);
  assert.equal(moved.active, aSheet);
  assert.deepEqual(focused(moved)?.leaf.content, term("b"));
  assert.deepEqual(moved.sheets.find((sheet) => sheet.id === bSheet)?.root, { type: "leaf", id: locate(moved, "term:c")?.leaf.id, content: term("c") });
});

test("moving a pane within one sheet rearranges it and keeps every pane", () => {
  // t1 | t2，再在右边加 t3：根是 ((t1|t2) | t3)。焦点回 t1，把 t2 搬到 t1 下面：((t1 / t2) | t3)。
  let ws = openAt(openTab(EMPTY_WORKSPACE, term("t1")), term("t2"), "right");
  ws = openAt(ws, term("t3"), "right");
  ws = focusPane(ws, locate(ws, "term:t1")?.leaf.id ?? "");
  const moved = openBeside(ws, term("t2"), "down");
  assert.equal(moved.sheets.length, 1);
  assert.deepEqual(focused(moved)?.leaf.content, term("t2"));
  const root = splitOf(moved);
  if (root.a.type !== "split") throw new Error("expected t1 / t2 on the left");
  assert.deepEqual(root.a.a, { type: "leaf", id: locate(moved, "term:t1")?.leaf.id, content: term("t1") });
  assert.deepEqual(root.a.b, { type: "leaf", id: locate(moved, "term:t2")?.leaf.id, content: term("t2") });
  assert.deepEqual(root.b, { type: "leaf", id: locate(moved, "term:t3")?.leaf.id, content: term("t3") });
});

test("a full sheet refuses the moved pane, so opening beside it still jumps", () => {
  let ws = openTab(EMPTY_WORKSPACE, term("t0"));
  for (let i = 1; i < MAX_PANES; i++) ws = openAt(ws, term(`t${i}`), i % 2 === 0 ? "right" : "down");
  const full = ws.active;
  ws = openTab(ws, term("t9"));
  const atFull = focusPane(ws, locate(ws, "term:t0")?.leaf.id ?? "");
  assert.equal(atFull.active, full);
  const jumped = openBeside(atFull, term("t9"), "right");
  // 满 8 格不接：焦点回到 t9 自己那页，满的那页一格不动。
  assert.equal(jumped.sheets.length, 2);
  assert.deepEqual(focused(jumped)?.leaf.content, term("t9"));
  assert.deepEqual(jumped.sheets.find((sheet) => sheet.id === full)?.root, atFull.sheets.find((sheet) => sheet.id === full)?.root);
});

test("clicking a pane focuses it and makes its sheet current", () => {
  const ws = openAt(openTab(EMPTY_WORKSPACE, term("t1")), term("t2"), "right");
  const first = locate(ws, "term:t1")?.leaf.id ?? "";
  const clicked = focusPane(ws, first);
  assert.equal(focused(clicked)?.leaf.id, first);
  assert.equal(focusPane(clicked, first), clicked);
  assert.equal(focusPane(clicked, "nope"), clicked);
});

test("divider ratios are set through the model and clamped", () => {
  const ws = openAt(openTab(EMPTY_WORKSPACE, term("t1")), term("t2"), "right");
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
  const ws = openTab(openTab(EMPTY_WORKSPACE, term("t1")), staff("alice"));
  assert.equal(ws.sheets.length, 2);
  // 切到终端标签页：员工标签页还在（WK3 起常驻，未保存检查只在换员工、关标签页两处问）。
  const back = openTab(ws, term("t1"));
  assert.equal(back.sheets.length, 2);
  assert.deepEqual(locate(back, "staff:alice")?.leaf.content, staff("alice"));
  assert.equal(back.active, ws.sheets[0]?.id);
  assert.deepEqual(removedContents(ws, back), []);
  // 切回员工标签页：还是同一个员工，不新建。
  assert.equal(openTab(back, staff("alice")).sheets.length, 2);
});

test("opening in a new tab always adds a sheet, even with a split sheet to reuse", () => {
  const ws = openTab(EMPTY_WORKSPACE, term("t1"));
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
  let ws = openTab(EMPTY_WORKSPACE, term("t1"));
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
  const ws = open(openTab(EMPTY_WORKSPACE, term("t1")), { content: { kind: "flow" }, where: "tab" });
  const first = ws.sheets[0]?.id ?? "";
  const closed = closeSheet(ws, first);
  assert.equal(closed.sheets.length, 1);
  assert.equal(closed.active, ws.sheets[1]?.id);
  assert.deepEqual(removedContents(ws, closed), [term("t1")]);
  const second = ws.sheets[1];
  assert.ok(second !== undefined);
  assert.deepEqual(sheetContent(second), { content: { kind: "flow" }, others: 0 });
});

test("restoring rebinds terminals by name and reports the ones that are gone", () => {
  let ws = openTab(EMPTY_WORKSPACE, term("t1", "alice-crew"));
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

test("a thirteenth tab closes nothing", () => {
  // 交互模型 v2 S2：内存里不设上限（v1 满 12 个就静默关掉最久没看的）；cookie 只存最近用过的 12 个（serialize.ts）。
  let ws = EMPTY_WORKSPACE;
  for (let i = 0; i <= STORED_SHEETS; i++) ws = openTab(ws, term(`t${i}`));
  assert.equal(ws.sheets.length, STORED_SHEETS + 1);
  const more = openTab(ws, staff("alice"));
  assert.equal(more.sheets.length, STORED_SHEETS + 2);
  assert.deepEqual(removedContents(ws, more), []);
  assert.deepEqual(locate(more, "term:t0")?.leaf.content, term("t0"));
});

test("a page-opened shell is matched by address only, never rebound by name", () => {
  // hc 重启后新开的 shell 又叫 shell-1：恢复出来的那一格不能接到它上面（关闭即结束，会把它结束掉）。
  let ws = openTab(EMPTY_WORKSPACE, term("t5", "shell-1"));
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
  const one = open(EMPTY_WORKSPACE, { content: { kind: "flow" }, where: "tab" });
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
  let ws = open(EMPTY_WORKSPACE, { content: { kind: "flow" }, where: "tab" });
  ws = open(ws, { content: { kind: "staff", name: "alice" }, where: "tab" });
  ws = open(ws, { content: { kind: "settings", section: null }, where: "tab" });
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
  let ws = open(EMPTY_WORKSPACE, { content: { kind: "term", address: "t1", name: "one" }, where: "tab" });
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
  let ws = open(EMPTY_WORKSPACE, { content: { kind: "term", address: "t1", name: "one" }, where: "tab" });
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
  let ws = open(EMPTY_WORKSPACE, { content: { kind: "term", address: "t1", name: "one" }, where: "tab" });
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
  let ws = open(EMPTY_WORKSPACE, { content: { kind: "term", address: "t1", name: "one" }, where: "tab" });
  const first = ws.sheets[0];
  if (first === undefined) return;
  ws = open(ws, { content: { kind: "staff", name: "alice" }, where: "tab" });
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
  let ws = open(EMPTY_WORKSPACE, { content: { kind: "term", address: "t1", name: "one" }, where: "tab" });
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
  let ws = open(EMPTY_WORKSPACE, { content: { kind: "term", address: "t1", name: "one" }, where: "tab" });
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
  let ws = open(EMPTY_WORKSPACE, { content: { kind: "term", address: "t1", name: "one" }, where: "tab" });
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

test("only the active sheet's terminals are visible for the directory poll", () => {
  // 第一页：t1 | t2（分屏）；第二页：员工页。V3 只轮询看得见的格子（评审 R3）。
  let ws = openTab(EMPTY_WORKSPACE, term("t1"));
  const first = ws.active;
  if (first === null) return;
  ws = openAt(ws, term("t2"), "right");
  assert.deepEqual(activeTerminals(ws), ["t1", "t2"]);
  ws = openTab(ws, staff("alice"));
  assert.deepEqual(activeTerminals(ws), [], "a staff sheet holds no terminals");
  ws = activate(ws, first);
  assert.deepEqual(activeTerminals(ws), ["t1", "t2"], "switching back shows the same terminals again");
});

test("cleanTitle trims, flattens control characters and caps the length", () => {
  assert.equal(cleanTitle("  构建  "), "构建");
  assert.equal(cleanTitle("a\tb\nc"), "a b c");
  assert.equal(cleanTitle("   "), null);
  assert.equal(cleanTitle(""), null);
  // 码点计长度：40 个汉字留下前 40 个，不劈开代理对。
  const long = "成".repeat(50);
  assert.equal([...(cleanTitle(long) ?? "")].length, TAB_TITLE_MAX);
  // 代理对不劈开：40 个 emoji 全留下（UTF-16 长度 80，码点 40）。
  const emoji = cleanTitle("😀".repeat(41)) ?? "";
  assert.equal([...emoji].length, TAB_TITLE_MAX);
  assert.equal(emoji.length, TAB_TITLE_MAX * 2);
  assert.equal(emoji.includes("\uFFFD"), false);
});

test("renameSheet keeps the custom name until it is cleared", () => {
  const ws = openTab(EMPTY_WORKSPACE, term("t14m"));
  const id = ws.active;
  assert.ok(id !== null);
  const named = renameSheet(ws, id, "  构建日志  ");
  assert.equal(named.sheets[0]?.title, "构建日志");
  // 清空回自动名（herdr 的「空名 = 恢复默认」）。
  assert.equal(renameSheet(named, id, "")?.sheets[0]?.title, null);
  // 不存在的标签页：原样返回。
  assert.deepEqual(renameSheet(ws, "nope", "x"), ws);
});

test("sheetsToClose picks what a right-click on a tab closes", () => {
  let ws = openTab(EMPTY_WORKSPACE, term("t1m"));
  ws = openTab(ws, term("t2m"));
  ws = openTab(ws, term("t3m"));
  const active = ws.active;
  assert.ok(active !== null);
  assert.deepEqual(sheetsToClose(ws, "close", active), [active]);
  assert.deepEqual(new Set(sheetsToClose(ws, "close-others", active)), new Set(ws.sheets.filter((s) => s.id !== active).map((s) => s.id)));
  assert.deepEqual(new Set(sheetsToClose(ws, "close-all", active)), new Set(ws.sheets.map((s) => s.id)));
  // 这一页已经不在：什么都不关。
  assert.deepEqual(sheetsToClose(ws, "close", "gone"), []);
});

test("setPinned keeps pinned tabs in one left-hand group", () => {
  let ws = openTab(EMPTY_WORKSPACE, term("t1p"));
  ws = openTab(ws, term("t2p"));
  ws = openTab(ws, term("t3p"));
  const [first, second, third] = ws.sheets.map((sheet) => sheet.id);
  assert.ok(first !== undefined && second !== undefined && third !== undefined);
  // 固定第二个：它挪到最左边（固定组只有一个，所以就是第 0 位）。
  const pinned = setPinned(ws, second, true);
  assert.deepEqual(pinned.sheets.map((sheet) => sheet.id), [second, first, third]);
  assert.equal(pinned.sheets[0]?.pinned, true);
  // 再固定第三个：排到固定组末尾，不插队。
  const two = setPinned(pinned, third, true);
  assert.deepEqual(two.sheets.map((sheet) => sheet.id), [second, third, first]);
  assert.equal(pinnedCount(two), 2);
  // 取消固定第二个：回到非固定组的开头。
  const back = setPinned(two, second, false);
  assert.deepEqual(back.sheets.map((sheet) => sheet.id), [third, second, first]);
  // 状态没变、找不到：原对象返回（不写 cookie）。
  assert.equal(setPinned(back, third, true), back);
  assert.equal(setPinned(back, "nope", true), back);
  // 布局其余部分不动。
  assert.equal(back.active, two.active);
  assert.deepEqual(back.recent, two.recent);
});

test("canMoveSheet refuses to cross the boundary between pinned and unpinned tabs", () => {
  let ws = openTab(EMPTY_WORKSPACE, term("t1q"));
  ws = openTab(ws, term("t2q"));
  ws = openTab(ws, term("t3q"));
  const [first, second, third] = ws.sheets.map((sheet) => sheet.id);
  assert.ok(first !== undefined && second !== undefined && third !== undefined);
  ws = setPinned(ws, second, true);
  // 现在是 [second(固定), first, third]。
  assert.equal(canMoveSheet(ws, second, 1), false, "a pinned tab cannot leave the pinned group");
  assert.equal(canMoveSheet(ws, second, 0), false, "no move at all");
  assert.equal(canMoveSheet(ws, first, 0), false, "an unpinned tab cannot go before the pinned one");
  assert.equal(canMoveSheet(ws, first, 2), true, "but it can move within its own group");
  assert.equal(canMoveSheet(ws, third, 1), true);
  assert.equal(canMoveSheet(ws, "nope", 1), false);
  // 模型也照这个拒绝：跨界的拖动当没发生。
  assert.equal(moveSheet(ws, first, 0), ws);
  assert.deepEqual(moveSheet(ws, first, 2).sheets.map((sheet) => sheet.id), [second, third, first]);
  // 两个都固定时可以互换。
  const two = setPinned(ws, first, true);
  assert.equal(canMoveSheet(two, first, 0), true);
});

test("pinned tabs survive close, close others and close all", () => {
  let ws = openTab(EMPTY_WORKSPACE, term("t1r"));
  ws = openTab(ws, term("t2r"));
  ws = openTab(ws, term("t3r"));
  const [first, second, third] = ws.sheets.map((sheet) => sheet.id);
  assert.ok(first !== undefined && second !== undefined && third !== undefined);
  ws = setPinned(ws, first, true);
  // × 与 Ctrl+Shift+W 都看 canCloseSheet。
  assert.equal(canCloseSheet(ws, first), false);
  assert.equal(canCloseSheet(ws, second), true);
  assert.deepEqual(sheetsToClose(ws, "close", first), [], "a pinned tab cannot be closed on its own");
  assert.deepEqual(sheetsToClose(ws, "close", second), [second]);
  assert.deepEqual(new Set(sheetsToClose(ws, "close-others", second)), new Set([third]));
  assert.deepEqual(sheetsToClose(ws, "close-all", second), [second, third]);
  assert.equal(canCloseSheet(ws, "nope"), false);
  // 全部固定：两个关闭项都不关任何东西（菜单也置灰）。
  const all = setPinned(setPinned(ws, second, true), third, true);
  assert.deepEqual(sheetsToClose(all, "close-all", first), []);
  assert.deepEqual(sheetsToClose(all, "close-others", first), []);
});

test("Ctrl+Shift+W on a split tab closes the whole tab, pinned tabs stay", () => {
  // 用户 2026-12-04：Ctrl+Shift+W 与标签上的 × 同一条路径（`closeTab` → `sheetsToClose(ws, "close", 聚焦页)`），
  // 分屏页整页关掉，不是只关聚焦的那一格。
  let ws = openTab(EMPTY_WORKSPACE, term("t4a"));
  ws = open(ws, { content: term("t4b"), where: "right" });
  const split = ws.sheets[0];
  assert.ok(split !== undefined && split.root.type === "split", "the tab is split");
  assert.deepEqual(sheetsToClose(ws, "close", split.id), [split.id]);
  // 固定页不受 Ctrl+Shift+W 影响：要先取消固定（`canCloseSheet`）。
  ws = setPinned(ws, split.id, true);
  assert.equal(canCloseSheet(ws, split.id), false);
  assert.deepEqual(sheetsToClose(ws, "close", split.id), []);
});

test("close-tab targets the whole tab, close-pane keeps to the focused pane", () => {
  // 用户 2026-12-04：Ctrl+Shift+W 关整个标签页（这次修的就是这处接线），标题栏 × / 右键「关闭面板」只关一格。
  let ws = openTab(EMPTY_WORKSPACE, term("t4a"));
  ws = open(ws, { content: term("t4b"), where: "right" });
  const split = ws.sheets[0];
  const leaf = focused(ws)?.leaf;
  assert.ok(split !== undefined && leaf !== undefined, "the split tab has a focused pane");
  assert.deepEqual(closeTarget(ws, "close-tab"), { kind: "sheet", id: split.id });
  assert.deepEqual(closeTarget(ws, "close-pane"), { kind: "leaf", id: leaf.id });
  // 固定页上照样给整页：能不能关由 `sheetsToClose` 过滤，命令本身不按标签页类型变。
  ws = setPinned(ws, split.id, true);
  assert.deepEqual(closeTarget(ws, "close-tab"), { kind: "sheet", id: split.id });
  // 没有聚焦的格子（空工作区）什么都不关。
  assert.equal(closeTarget(EMPTY_WORKSPACE, "close-tab"), null);
});

test("a click that opens new content lands in the preview tab", () => {
  // 用户 2026-12-02：单击左栏 / 协作图打开的先当预览，下次再打开别的东西就换掉它，不新开标签页。
  const first = open(EMPTY_WORKSPACE, { content: staff("alice"), where: "tab", preview: true });
  assert.equal(first.sheets.length, 1);
  assert.equal(first.sheets[0]?.preview, true);
  assert.equal(activeTerminals(first).length, 0);
  const second = open(first, { content: staff("bob"), where: "tab", preview: true });
  assert.equal(second.sheets.length, 1);
  // 换的是同一个标签页（位置不变），不是新开一个再关掉旧的。
  assert.equal(second.sheets[0]?.id, first.sheets[0]?.id);
  assert.deepEqual(focused(second)?.leaf.content, staff("bob"));
  assert.equal(second.sheets[0]?.preview, true);
  assert.equal(second.active, second.sheets[0]?.id);
});

test("content that is already open is shown instead of replacing the preview", () => {
  // 已经开着的东西先切过去（O1），不拿它去顶掉预览标签。
  const shown = open(openTab(openTab(EMPTY_WORKSPACE, term("t1")), staff("carol")), {
    content: staff("alice"),
    where: "tab",
    preview: true,
  });
  const again = open(shown, { content: term("t1"), where: "tab", preview: true });
  assert.equal(again.sheets.length, shown.sheets.length);
  const alice = locate(again, "staff:alice");
  assert.notEqual(alice, null);
  assert.deepEqual(focused(again)?.leaf.content, term("t1"));
});

test("a preview only lives until the user edits, types or touches the tab", () => {
  // 转常驻的五条路：内容里的改动（`commitPreview`）、键盘输入（终端）、双击标签、固定、重命名、拖动重排、拆格。
  const preview = open(EMPTY_WORKSPACE, { content: staff("alice"), where: "tab", preview: true });
  const id = preview.sheets[0]?.id ?? "";
  assert.equal(previewSheet(preview)?.id, id);
  assert.equal(commitPreview(preview, id).sheets[0]?.preview, false);
  assert.equal(commitPreview(preview, "nope"), preview);
  assert.equal(renameSheet(preview, id, "档案").sheets[0]?.preview, false);
  assert.equal(setPinned(preview, id, true).sheets[0]?.preview, false);
  // 先把预览转常驻，再开两个常驻页：有预览在时打开新东西会换掉它，不会新开。
  const kept = commitPreview(preview, id);
  const moved = open(open(kept, { content: term("t1"), where: "tab", preview: false }), {
    content: term("t2"),
    where: "tab",
    preview: false,
  });
  assert.equal(moveSheet(moved, id, 1).sheets.find((sheet) => sheet.id === id)?.preview, false);
  // 预览被别人换掉之后，预览位就跟着新内容走了（旧的 `alice` 不再有标签页）。
  const replaced = open(preview, { content: staff("bob"), where: "tab", preview: true });
  assert.equal(locate(replaced, "staff:alice"), null);
  assert.equal(previewSheet(replaced)?.id, id);
});

test("a preview never survives as a second preview or as a shell tab", () => {
  // 全局最多一个预览；网页 shell 打开时就给 `preview: false`，模型不会再把它标成预览。
  const ws = open(EMPTY_WORKSPACE, { content: term("t9"), where: "tab", preview: false });
  assert.equal(ws.sheets[0]?.preview, false);
  assert.equal(previewSheet(ws), null);
  const two = open(
    open(ws, { content: staff("alice"), where: "tab", preview: true }),
    { content: { kind: "flow" }, where: "tab", preview: true },
  );
  assert.equal(two.sheets.filter((sheet) => sheet.preview).length, 1);
});

test("a permanent open keeps the preview instead of landing in it", () => {
  // 评审 P2-1：有预览时打开网页 shell（`preview: false`）必须另起一页，并把预览留着。
  const previewing = open(EMPTY_WORKSPACE, { content: staff("alice"), where: "tab", preview: true });
  const opened = open(previewing, { content: term("t9"), where: "tab", preview: false });
  assert.equal(opened.sheets.length, 2);
  assert.deepEqual(
    opened.sheets.map((sheet) => [sheetContent(sheet)?.content.kind, sheet.preview, sheet.id === opened.active]),
    [
      ["staff", true, false],
      ["term", false, true],
    ],
  );
  // 预览还在原处：下一次预览打开仍然替换它，而不是替换 shell 那一页。
  const replaced = open(opened, { content: staff("bob"), where: "tab", preview: true });
  assert.equal(replaced.sheets.length, 2);
  assert.equal(sheetContent(replaced.sheets[0]!)?.content.kind, "staff");
  assert.equal(replaced.sheets[0]?.preview, true);
  assert.equal(sheetContent(replaced.sheets[1]!)?.content.kind, "term");
});

test("a split never opens as a preview", () => {
  // 评审 P2-2：预览页在时「分屏打开」不能造出第二个预览；拆格一律常驻。
  const previewing = open(EMPTY_WORKSPACE, { content: staff("alice"), where: "tab", preview: true });
  const split = open(previewing, { content: term("t14"), where: "right", preview: true });
  assert.equal(split.sheets.length, 2);
  assert.equal(split.sheets.filter((sheet) => sheet.preview).length, 1);
  assert.equal(split.sheets[1]?.preview, false);
  // 拆进已有页也把那一页转常驻。
  const commit = open(
    open(EMPTY_WORKSPACE, { content: staff("alice"), where: "tab", preview: true }),
    { content: term("t14"), where: "down", preview: true },
  );
  assert.equal(commit.sheets.filter((sheet) => sheet.preview).length, 1);
});

// ---- 关闭标签页后的落点（用户 2026-12-03：「应该要跳转到他相邻的 tab」，照 VS Code）----

/** 一排标签页 s1…sN，每页一个终端；`active` 是当前页，`recent` 故意和标签栏顺序不同。 */
function row(n: number, active: string, extra: Partial<Record<string, Partial<Sheet>>> = {}): Workspace {
  const sheets: Sheet[] = Array.from({ length: n }, (_, i) => {
    const id = `s${i + 1}`;
    const leaf: PaneNode<Content> = { type: "leaf", id: `p${i + 1}`, content: term(`t${i + 1}`) };
    return { id, root: leaf, focus: leaf.id, title: null, pinned: false, preview: false, ...extra[id] };
  });
  const recent = [active, ...sheets.map((s) => s.id).reverse().filter((id) => id !== active)];
  return { sheets, active, recent, seq: n + 1 };
}

const ids = (ws: Workspace) => ws.sheets.map((sheet) => sheet.id);

test("closing the active tab activates its right neighbour, or the left one at the end", () => {
  // 中间：右边那一页，不是「最近用过」的那一页（recent 里 s4 排第二）。
  assert.equal(closeSheet(row(4, "s2"), "s2").active, "s3");
  // 最左：右边。
  assert.equal(closeSheet(row(4, "s1"), "s1").active, "s2");
  // 最右：没有右边，取左边。
  assert.equal(closeSheet(row(4, "s4"), "s4").active, "s3");
  // 最后一页：空工作区。
  const last = closeSheet(row(1, "s1"), "s1");
  assert.equal(last.active, null);
  assert.deepEqual(last.sheets, []);
  assert.equal(neighborAfterClose(row(3, "s1").sheets, "nope"), null);
});

test("closing a tab that is not active keeps the active tab", () => {
  const ws = row(4, "s3");
  for (const id of ["s1", "s2", "s4"]) {
    const next = closeSheet(ws, id);
    assert.equal(next.active, "s3", id);
    assert.ok(!ids(next).includes(id));
  }
  assert.equal(closeSheet(ws, "nope"), ws);
});

test("batch closes land on the nearest surviving tab of the active one", () => {
  const closeAll = (ws: Workspace, action: "close-others" | "close-all", on: string) =>
    sheetsToClose(ws, action, on).reduce(closeSheet, ws);
  // 关闭其他（在当前页上）：当前页不动。
  assert.equal(closeAll(row(4, "s2"), "close-others", "s2").active, "s2");
  // 在别的页上「关闭其他」：当前页被关，落到它右边留下来的那一页。
  const others = closeAll(row(4, "s2"), "close-others", "s3");
  assert.deepEqual(ids(others), ["s3"]);
  assert.equal(others.active, "s3");
  // 当前页在最右、留下的在最左：右边没有了，往左找到留下的那一页。
  assert.equal(closeAll(row(4, "s4"), "close-others", "s1").active, "s1");
  // 关闭全部：固定页留下，当前页落在固定页上。
  const pinned = row(4, "s3", { s1: { pinned: true } });
  const all = closeAll(pinned, "close-all", "");
  assert.deepEqual(ids(all), ["s1"]);
  assert.equal(all.active, "s1");
  // 一页都不剩：空工作区。
  assert.equal(closeAll(row(3, "s2"), "close-all", "").active, null);
});

test("pinned and preview tabs are neighbours like any other", () => {
  // 右边是预览页：照样激活它（预览照旧是预览）。
  const preview = closeSheet(row(3, "s2", { s3: { preview: true } }), "s2");
  assert.equal(preview.active, "s3");
  assert.equal(preview.sheets.find((s) => s.id === "s3")?.preview, true);
  // 左边是固定页、右边没有：激活固定页。
  assert.equal(closeSheet(row(2, "s2", { s1: { pinned: true } }), "s2").active, "s1");
  // 关掉的是预览页本身：同样按位置挑邻居。
  assert.equal(closeSheet(row(3, "s3", { s3: { preview: true } }), "s3").active, "s2");
});

test("closing the last pane of the active tab moves to the neighbouring tab", () => {
  const ws = row(3, "s2");
  const next = close(ws, "p2");
  assert.deepEqual(ids(next), ["s1", "s3"]);
  assert.equal(next.active, "s3");
  assert.equal(focused(next)?.leaf.id, "p3");
  // 新的当前页排到「最近用过」最前（cookie 预算按它取舍）。
  assert.equal(next.recent[0], "s3");
});

const changes = (address: string, pick: Extract<Content, { kind: "changes" }>["pick"] = null): Content => ({ kind: "changes", address, name: null, pick });

test("there is at most one changes page: opening another agent's changes reuses it and brings it to the front", () => {
  assert.equal(contentKey(changes("m2")), "changes");
  assert.equal(contentKey(changes("m3")), "changes");
  assert.equal(placementOf("changes"), "sheet");
  const base = openTab(openTab(EMPTY_WORKSPACE, term("t1")), changes("m2"));
  const page = base.active;
  // 切到别的标签页，再要看 m3 的改动：还是那一页，内容换成 m3，并回到前台。
  const away = openTab(base, term("t2"));
  assert.notEqual(away.active, page);
  const next = openTab(away, changes("m3", { kind: "commit", sha: "abc", path: null }));
  assert.equal(next.sheets.filter((sheet) => isPageSheet(sheet) && sheet.root.type === "leaf" && sheet.root.content.kind === "changes").length, 1);
  assert.equal(next.sheets.length, away.sheets.length);
  assert.equal(next.active, page);
  assert.deepEqual(focused(next)?.leaf.content, changes("m3", { kind: "commit", sha: "abc", path: null }));
});

test("opening the changes page beside a pane still lands on the single page tab, never in the split", () => {
  const base = openTab(EMPTY_WORKSPACE, term("t1"));
  const next = open(base, { content: changes("m2"), where: "right" });
  assert.equal(next.sheets.length, 2);
  const page = next.sheets.find((sheet) => sheet.id === next.active);
  assert.ok(page !== undefined && isPageSheet(page));
  const at = focused(base)?.leaf.id;
  assert.ok(at !== undefined);
  const again = open(next, { content: changes("m3"), where: "down", at });
  assert.equal(again.sheets.length, 2);
  assert.equal(focused(again)?.leaf.content.kind, "changes");
});
