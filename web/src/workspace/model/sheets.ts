// 工作区：标签页、聚焦、内容键唯一、「打开」意图 → 新状态（PLAN §4.26）。纯数据 + 纯函数。
//
// WK1 外观不变：只有一个标签页、一个面板，「打开」就是把聚焦面板的内容换掉（`where: "replace"`）。
// 新标签页、向右 / 向下分屏的意图随 WK2、WK3 加进 `OpenIntent`。
//
// 页面（`pages/`、`flow/`、`shell/`）可以 import 这里的意图类型，把「要打开什么」交给工作区；它们不
// import 工作区的视图与注册表（arch.test.ts 检查）。

import { findLeaf, leaves, type Leaf, type PaneNode, removeLeaf, replaceContent } from "./tree.ts";

/** 面板或整页里放的内容。 */
export type Content =
  | { kind: "term"; address: string }
  | { kind: "flow" }
  | { kind: "staff"; name: string }
  | { kind: "settings"; section: "terminal" | null };

export type ContentKind = Content["kind"];

/** 内容键：整个工作区里每个键最多一处（同一个终端只开一次，员工页、设置、协作图各一个）。 */
export function contentKey(content: Content): string {
  return content.kind === "term" ? `term:${content.address}` : content.kind;
}

/** `pane`：进分屏树；`sheet`：整页单例（员工页、设置），不分屏。 */
export function placementOf(kind: ContentKind): "pane" | "sheet" {
  return kind === "staff" || kind === "settings" ? "sheet" : "pane";
}

export interface Sheet {
  id: string;
  root: PaneNode<Content>;
}

export interface Workspace {
  sheets: Sheet[];
  /** 当前标签页；没有标签页时为 `null`。 */
  active: string | null;
  /** 聚焦的面板（叶子 id）；没有时为 `null`。 */
  focus: string | null;
  /** 下一个 id 的序号（标签页 `s<n>`、面板 `p<n>`），让函数保持纯。 */
  seq: number;
}

export const EMPTY_WORKSPACE: Workspace = { sheets: [], active: null, focus: null, seq: 1 };

/** 「打开」意图：左栏、协作图节点、地址栏 hash 都发这个。 */
export interface OpenIntent {
  content: Content;
  /** `replace`：换掉聚焦面板的内容（没有面板时新建一个标签页）。 */
  where: "replace";
}

export interface Located {
  sheet: Sheet;
  leaf: Leaf<Content>;
}

/** 聚焦的面板及其所在的标签页。 */
export function focused(ws: Workspace): Located | null {
  const sheet = ws.sheets.find((entry) => entry.id === ws.active);
  if (sheet === undefined || ws.focus === null) return null;
  const leaf = findLeaf(sheet.root, ws.focus);
  return leaf === null ? null : { sheet, leaf };
}

/** 某个内容键在哪里开着。 */
export function locate(ws: Workspace, key: string): Located | null {
  for (const sheet of ws.sheets) {
    const leaf = leaves(sheet.root).find((entry) => contentKey(entry.content) === key);
    if (leaf !== undefined) return { sheet, leaf };
  }
  return null;
}

function withRoot(ws: Workspace, sheetId: string, root: PaneNode<Content>): Sheet[] {
  return ws.sheets.map((sheet) => (sheet.id === sheetId ? { ...sheet, root } : sheet));
}

/**
 * 打开一个内容。已经开着（内容键相同）就切过去并聚焦，内容换成新的（例如员工页换了员工、设置跳到
 * 「终端」一节）；否则换掉聚焦面板的内容，面板 id 不变；一个面板都没有时新建标签页。
 */
export function open(ws: Workspace, intent: OpenIntent): Workspace {
  const { content } = intent;
  const existing = locate(ws, contentKey(content));
  const target = existing ?? focused(ws);
  if (target !== null) {
    return {
      ...ws,
      sheets: withRoot(ws, target.sheet.id, replaceContent(target.sheet.root, target.leaf.id, content)),
      active: target.sheet.id,
      focus: target.leaf.id,
    };
  }
  const leaf: Leaf<Content> = { type: "leaf", id: `p${ws.seq + 1}`, content };
  const sheet: Sheet = { id: `s${ws.seq}`, root: leaf };
  return { sheets: [...ws.sheets, sheet], active: sheet.id, focus: leaf.id, seq: ws.seq + 2 };
}

/** 关闭一个面板：兄弟补位；标签页空了就关掉，焦点落到剩下的第一个标签页的第一个面板。 */
export function close(ws: Workspace, leafId: string): Workspace {
  const sheet = ws.sheets.find((entry) => findLeaf(entry.root, leafId) !== null);
  if (sheet === undefined) return ws;
  const root = removeLeaf(sheet.root, leafId);
  const sheets = root === null ? ws.sheets.filter((entry) => entry !== sheet) : withRoot(ws, sheet.id, root);
  const keepFocus = ws.focus !== leafId && sheets.some((entry) => findLeaf(entry.root, ws.focus ?? "") !== null);
  if (keepFocus) return { ...ws, sheets };
  const next = root !== null ? { ...sheet, root } : sheets[0];
  return {
    ...ws,
    sheets,
    active: next === undefined ? null : next.id,
    focus: next === undefined ? null : (leaves(next.root)[0]?.id ?? null),
  };
}

/** 关闭显示某些终端的面板（右键「退出」结束了它们，含组头连带结束的下级）。 */
export function closeTerminals(ws: Workspace, addresses: readonly string[]): Workspace {
  let next = ws;
  for (const address of addresses) {
    const at = locate(next, `term:${address}`);
    if (at !== null) next = close(next, at.leaf.id);
  }
  return next;
}

/**
 * 跟着地址栏走（WK1）：hash 指向一个内容 = 对它发一次「打开」；hash 空了 = 关掉聚焦面板（外观不变：
 * 只有一个面板时就是回到空状态）。分屏以后 hash 改成工作区的镜像，外部改 hash 仍是「打开」。
 */
export function follow(ws: Workspace, content: Content | null): Workspace {
  if (content !== null) return open(ws, { content, where: "replace" });
  const at = focused(ws);
  return at === null ? ws : close(ws, at.leaf.id);
}
