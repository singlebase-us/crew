// 工作区：标签页、聚焦、内容键唯一、「打开」意图 → 新状态（PLAN §4.26）。纯数据 + 纯函数。
//
// 两类标签页：分屏标签页（一棵分屏树，叶子里放终端或协作图）与整页标签页（员工页、设置，各最多一个，
// 根就是那一个叶子）。哪一类由根里的内容决定（`placementOf`），不另存一个字段，免得两处说法不一致。
// 每个标签页记住自己聚焦的面板：切回来时回到上次聚焦的那个。
//
// 页面（`pages/`、`flow/`、`shell/`）可以 import 这里的意图类型，把「要打开什么」交给工作区；它们不
// import 工作区的视图与注册表（arch.test.ts 检查）。

import { findLeaf, leaves, type Leaf, type PaneNode, removeLeafWithHeir, replaceContent } from "./tree.ts";

/** 面板或整页里放的内容。 */
export type Content =
  /** `name` 是 hc 的终端名（实例名、shell 名）：恢复布局时地址变了，按它接回（§4.26「布局持久化」）。 */
  | { kind: "term"; address: string; name: string | null }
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
  /** 这个标签页里聚焦的面板（叶子 id）。 */
  focus: string;
}

export interface Workspace {
  sheets: Sheet[];
  /** 当前标签页；没有标签页时为 `null`。聚焦的面板是它的 `focus`。 */
  active: string | null;
  /** 标签页 id，最近用过的在前：分屏内容要去「最近用过的分屏标签页」时按它找。 */
  recent: string[];
  /** 下一个 id 的序号（标签页 `s<n>`、面板 `p<n>`），让函数保持纯。 */
  seq: number;
}

export const EMPTY_WORKSPACE: Workspace = { sheets: [], active: null, recent: [], seq: 1 };

/** 「打开」意图：左栏、协作图节点、地址栏 hash 都发这个。 */
export interface OpenIntent {
  content: Content;
  /**
   * `replace`：已开着就切过去；没开着时按内容分流——整页内容去自己的标签页（没有就新建），分屏内容换掉
   * 「当前或最近用过的分屏标签页」的聚焦面板（一个都没有就新建）。向右 / 向下分屏、新标签页随 WK2 阶段 B 加。
   */
  where: "replace";
}

export interface Located {
  sheet: Sheet;
  leaf: Leaf<Content>;
}

/** 整页标签页：根是一个放着整页内容的叶子。 */
export function isPageSheet(sheet: Sheet): boolean {
  return sheet.root.type === "leaf" && placementOf(sheet.root.content.kind) === "sheet";
}

/** 当前标签页聚焦的面板。 */
export function focused(ws: Workspace): Located | null {
  const sheet = ws.sheets.find((entry) => entry.id === ws.active);
  if (sheet === undefined) return null;
  const leaf = findLeaf(sheet.root, sheet.focus);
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

/** 工作区里全部内容（按标签页、再按面板的顺序）。 */
export function contents(ws: Workspace): Content[] {
  return ws.sheets.flatMap((sheet) => leaves(sheet.root).map((leaf) => leaf.content));
}

/**
 * 上一份工作区里有、这一份里没有的内容（按内容键比）。工作区用它决定该结束谁（`PaneKind.dispose`）：
 * 会话的生命周期跟着模型走，不跟着 React 组件的挂载卸载走。
 */
export function removedContents(before: Workspace, after: Workspace): Content[] {
  const kept = new Set(contents(after).map(contentKey));
  return contents(before).filter((content) => !kept.has(contentKey(content)));
}

/** 员工页的内容（全工作区最多一个）：员工页「是哪个员工」以它为准，不看地址栏。 */
export function staffIn(ws: Workspace): Extract<Content, { kind: "staff" }> | null {
  const at = locate(ws, "staff");
  return at !== null && at.leaf.content.kind === "staff" ? at.leaf.content : null;
}

/** 把一个标签页挪到「最近用过」的最前面。 */
function touch(recent: readonly string[], id: string): string[] {
  return [id, ...recent.filter((entry) => entry !== id)];
}

function withRoot(ws: Workspace, sheetId: string, root: PaneNode<Content>, focus: string): Sheet[] {
  return ws.sheets.map((sheet) => (sheet.id === sheetId ? { ...sheet, root, focus } : sheet));
}

/**
 * 同一个内容键的新版本：员工页换了员工、设置跳到另一节都照新的来；终端的名字只补不丢——实例退出后在岗
 * 列表里查不到它，新来的 `name` 是 `null`，留着原来的，布局恢复时才有名字可接回。
 */
function merged(old: Content, next: Content): Content {
  if (old.kind === "term" && next.kind === "term" && next.name === null && old.address === next.address) return old;
  return next;
}

/** 切到某个标签页的某个面板，顺便把面板内容换成 `content`（同一个内容键的新版本，见 `merged`）。 */
function show(ws: Workspace, at: Located, content: Content): Workspace {
  content = contentKey(at.leaf.content) === contentKey(content) ? merged(at.leaf.content, content) : content;
  return {
    ...ws,
    sheets: withRoot(ws, at.sheet.id, replaceContent(at.sheet.root, at.leaf.id, content), at.leaf.id),
    active: at.sheet.id,
    recent: touch(ws.recent, at.sheet.id),
  };
}

function newSheet(ws: Workspace, content: Content): Workspace {
  const leaf: Leaf<Content> = { type: "leaf", id: `p${ws.seq + 1}`, content };
  const sheet: Sheet = { id: `s${ws.seq}`, root: leaf, focus: leaf.id };
  return { sheets: [...ws.sheets, sheet], active: sheet.id, recent: touch(ws.recent, sheet.id), seq: ws.seq + 2 };
}

/** 打开一个内容（见 `OpenIntent.where`）。 */
export function open(ws: Workspace, intent: OpenIntent): Workspace {
  const { content } = intent;
  const existing = locate(ws, contentKey(content));
  if (existing !== null) return show(ws, existing, content);
  if (placementOf(content.kind) === "sheet") return newSheet(ws, content);
  // 分屏内容：当前是分屏标签页就用它，否则用最近用过的分屏标签页（`recent` 的第一个就是当前标签页）。
  const target = ws.recent
    .map((id) => ws.sheets.find((sheet) => sheet.id === id))
    .find((sheet): sheet is Sheet => sheet !== undefined && !isPageSheet(sheet));
  if (target === undefined) return newSheet(ws, content);
  const leaf = findLeaf(target.root, target.focus) ?? leaves(target.root)[0];
  return leaf === undefined ? newSheet(ws, content) : show(ws, { sheet: target, leaf }, content);
}

/**
 * 关闭一个面板：兄弟补位，这个标签页的焦点落到补位的第一个面板；标签页空了就关掉，当前标签页换成
 * 最近用过的那个。
 */
export function close(ws: Workspace, leafId: string): Workspace {
  const sheet = ws.sheets.find((entry) => findLeaf(entry.root, leafId) !== null);
  if (sheet === undefined) return ws;
  const { root, heir } = removeLeafWithHeir(sheet.root, leafId);
  if (root !== null) {
    const focus = sheet.focus === leafId ? (heir ?? leaves(root)[0]?.id ?? sheet.focus) : sheet.focus;
    return { ...ws, sheets: withRoot(ws, sheet.id, root, focus) };
  }
  const sheets = ws.sheets.filter((entry) => entry !== sheet);
  const recent = ws.recent.filter((id) => id !== sheet.id);
  const active = ws.active === sheet.id ? (recent[0] ?? sheets[0]?.id ?? null) : ws.active;
  return { ...ws, sheets, recent, active };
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
 * 跟着地址栏走（WK1 的桥，WK2 阶段 B 换成左栏直接发意图、hash 只做镜像）：hash 指向一个内容 = 对它发
 * 一次「打开」，然后只留下当前标签页——视图现在只画当前标签页，留着别的标签页就是看不见却还连着的
 * 终端；去掉它们，被去掉的内容由工作区结束（离开终端页即断开，同改之前）。hash 空了 = 关掉聚焦面板。
 */
export function follow(ws: Workspace, content: Content | null): Workspace {
  if (content === null) {
    const at = focused(ws);
    return at === null ? ws : close(ws, at.leaf.id);
  }
  const next = open(ws, { content, where: "replace" });
  return {
    ...next,
    sheets: next.sheets.filter((sheet) => sheet.id === next.active),
    recent: next.active === null ? [] : [next.active],
  };
}
