// 工作区：标签页、聚焦、内容键唯一、「打开」意图 → 新状态（PLAN §4.26）。纯数据 + 纯函数。
//
// 两类标签页：分屏标签页（一棵分屏树，叶子里放终端或协作图）与整页标签页（员工页、设置，各最多一个，
// 根就是那一个叶子）。哪一类由根里的内容决定（`placementOf`），不另存一个字段，免得两处说法不一致。
// 每个标签页记住自己聚焦的面板：切回来时回到上次聚焦的那个。
//
// 页面（`pages/`、`flow/`、`shell/`）可以 import 这里的意图类型，把「要打开什么」交给工作区；它们不
// import 工作区的视图与注册表（arch.test.ts 检查）。

import {
  findLeaf,
  leaves,
  type Leaf,
  moveLeaf,
  neighbor,
  type PaneNode,
  placeBeside,
  removeLeaf,
  removeLeafWithHeir,
  replaceContent,
  setRatio,
  type Side,
  type SplitPath,
} from "./tree.ts";

/** 上限（§4.26「布局持久化」）：标签页 12 个、每个分屏标签页 8 格。 */
export const MAX_SHEETS = 12;
export const MAX_PANES = 8;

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
   * 已开着就切过去（内容键全工作区唯一）；没开着时按内容分流：整页内容去自己的标签页（没有就新建）；分屏内容
   * 去「当前或最近用过的分屏标签页」——`replace` 换掉它的聚焦面板，`left` / `right` / `up` / `down` 把那一格
   * 一分为二、新内容在那一侧（这一页已经满 8 格时退回 `replace`）；一个分屏标签页都没有就新建。
   * `tab` 不管有没有分屏标签页，都新开一个（WK3 的左栏右键「新标签页打开」）。
   *
   * `at` 是叶子 id（WK5 把左栏的行拖到某一格上）：拆那一格、用它所在的标签页；它不在树上时才按上面的规则找。
   */
  where: "replace" | "left" | "right" | "up" | "down" | "tab";
  at?: string;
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
  // 满 12 个：先关掉最久没看的那个（它里面的内容随之由工作区结束）。
  const full = ws.sheets.length >= MAX_SHEETS ? ws.recent[ws.recent.length - 1] : undefined;
  const base = full === undefined ? ws : closeSheet(ws, full);
  const leaf: Leaf<Content> = { type: "leaf", id: `p${base.seq + 1}`, content };
  const sheet: Sheet = { id: `s${base.seq}`, root: leaf, focus: leaf.id };
  return { sheets: [...base.sheets, sheet], active: sheet.id, recent: touch(base.recent, sheet.id), seq: base.seq + 2 };
}

export function closeSheet(ws: Workspace, sheetId: string): Workspace {
  const sheets = ws.sheets.filter((sheet) => sheet.id !== sheetId);
  const recent = ws.recent.filter((id) => id !== sheetId);
  const active = ws.active === sheetId ? (recent[0] ?? sheets[0]?.id ?? null) : ws.active;
  return { ...ws, sheets, recent, active };
}

/** 打开一个内容（见 `OpenIntent.where`）。 */
export function open(ws: Workspace, intent: OpenIntent): Workspace {
  const { content } = intent;
  const existing = locate(ws, contentKey(content));
  if (existing !== null) return show(ws, existing, content);
  if (placementOf(content.kind) === "sheet" || intent.where === "tab") return newSheet(ws, content);
  // 分屏内容：拖到的那一页优先；否则当前是分屏标签页就用它，再否则用最近用过的分屏标签页。
  const at = intent.at;
  const wanted = at === undefined ? undefined : ws.sheets.find((sheet) => findLeaf(sheet.root, at) !== null);
  const target =
    wanted ??
    ws.recent
      .map((id) => ws.sheets.find((sheet) => sheet.id === id))
      .find((sheet): sheet is Sheet => sheet !== undefined && !isPageSheet(sheet));
  if (target === undefined) return newSheet(ws, content);
  const leaf = (at === undefined ? null : findLeaf(target.root, at)) ?? findLeaf(target.root, target.focus) ?? leaves(target.root)[0];
  if (leaf === undefined) return newSheet(ws, content);
  if (intent.where === "replace" || leaves(target.root).length >= MAX_PANES) return show(ws, { sheet: target, leaf }, content);
  const added: Leaf<Content> = { type: "leaf", id: `p${ws.seq}`, content };
  const root = placeBeside(target.root, leaf.id, intent.where, added);
  return {
    ...ws,
    sheets: withRoot(ws, target.id, root, added.id),
    active: target.id,
    recent: touch(ws.recent, target.id),
    seq: ws.seq + 1,
  };
}

/** 点了某个面板：它所在的标签页成为当前标签页，它成为那一页的焦点。 */
export function focusPane(ws: Workspace, leafId: string): Workspace {
  const sheet = ws.sheets.find((entry) => findLeaf(entry.root, leafId) !== null);
  if (sheet === undefined || (ws.active === sheet.id && sheet.focus === leafId)) return ws;
  return {
    ...ws,
    sheets: ws.sheets.map((entry) => (entry === sheet ? { ...entry, focus: leafId } : entry)),
    active: sheet.id,
    recent: touch(ws.recent, sheet.id),
  };
}

/** 拖分隔条：改某个标签页里某个拆分节点的比例（夹过，见 `tree.ts` 的 `clampRatio`）。 */
export function setSplitRatio(ws: Workspace, sheetId: string, path: SplitPath, ratio: number, min = 0): Workspace {
  const sheet = ws.sheets.find((entry) => entry.id === sheetId);
  if (sheet === undefined) return ws;
  const root = setRatio(sheet.root, path, ratio, min);
  return root === sheet.root ? ws : { ...ws, sheets: ws.sheets.map((entry) => (entry === sheet ? { ...entry, root } : entry)) };
}

/** 点到某个标签页：它成为当前标签页（页内焦点不动）。 */
export function activate(ws: Workspace, sheetId: string): Workspace {
  if (ws.active === sheetId || !ws.sheets.some((sheet) => sheet.id === sheetId)) return ws;
  return { ...ws, active: sheetId, recent: touch(ws.recent, sheetId) };
}

/**
 * `Ctrl+Tab` / `Ctrl+Shift+Tab` 切到哪：按标签栏的顺序下一个 / 上一个，到头绕回。只有一个标签页
 * （或找不到当前标签页）时没有可切的，返回 `null`——按键仍然要吞掉（不吞 `Tab` 会作为 0x09 发给
 * 终端，§4.26「快捷键」），所以「有没有可切的」与「拦不拦」是两件事，调用方都按拦下处理。
 */
export function cycleTarget(ws: Workspace, step: 1 | -1): string | null {
  if (ws.sheets.length < 2) return null;
  const at = ws.sheets.findIndex((sheet) => sheet.id === ws.active);
  if (at < 0) return null;
  return ws.sheets[(at + step + ws.sheets.length) % ws.sheets.length]?.id ?? null;
}

/** `Ctrl+Tab` / `Ctrl+Shift+Tab`：切到 `cycleTarget` 指的标签页（没有可切的就原样返回）。 */
export function cycle(ws: Workspace, step: 1 | -1): Workspace {
  const target = cycleTarget(ws, step);
  return target === null ? ws : activate(ws, target);
}

/**
 * 标签页上显示哪个内容：分屏标签页看它聚焦的面板，整页标签页就是那个叶子。标签栏用它决定名字
 * （名字怎么取由调用方给，视图层不认员工和终端）。
 */
export function sheetContent(sheet: Sheet): Content | null {
  const leaf = findLeaf(sheet.root, sheet.focus) ?? leaves(sheet.root)[0];
  return leaf === undefined ? null : leaf.content;
}

/** 在线的终端（`/api/instances` 里的实例、组头上级、网页新开的 shell）：恢复布局时按它接回。 */
export interface LiveTerminal {
  address: string;
  name: string | null;
  /** 网页新开的 shell（`/api/instances` 的 `shells`）：它的名字 `shell-<n>` 会被重复使用，不按名接回。 */
  shell: boolean;
}

/**
 * 恢复布局之后对一遍在线终端（§4.26「布局持久化」）：地址还在的不动；地址不在了、但有同名的在线终端
 * （`crew revive` 用原实例名接回）就换成新地址；同名终端已经在别的面板里开着时，这一格关掉（内容唯一）。
 * 都对不上的地址交给调用方（`App` 直接去掉那一格，交互模型 v2 X3），不去握手。
 *
 * 网页 shell 只按地址、不按名接回（架构评审 R1）：`shell-<n>` 取最小的空号，hc 重启后新开的 shell 又叫
 * `shell-1`；接到它上面，用户一关格子（shell 格关闭即结束）就把别人的 shell 结束了。
 */
export function rebind(ws: Workspace, live: readonly LiveTerminal[]): { ws: Workspace; gone: string[] } {
  const addresses = new Set(live.map((entry) => entry.address));
  let next = ws;
  const gone: string[] = [];
  for (const content of contents(ws)) {
    if (content.kind !== "term" || addresses.has(content.address)) continue;
    const match = content.name === null ? undefined : live.find((entry) => entry.name === content.name && !entry.shell);
    const at = locate(next, contentKey(content));
    if (at === null) continue;
    if (match === undefined) {
      gone.push(content.address);
      continue;
    }
    const moved: Content = { kind: "term", address: match.address, name: content.name };
    if (locate(next, contentKey(moved)) !== null) {
      next = close(next, at.leaf.id);
      continue;
    }
    next = {
      ...next,
      sheets: next.sheets.map((sheet) => (sheet === at.sheet ? { ...sheet, root: replaceContent(sheet.root, at.leaf.id, moved) } : sheet)),
    };
  }
  return { ws: next, gone };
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
  return closeSheet(ws, sheet.id);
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

// ---- 拖拽（WK5）----

/** 与某个方向的邻格交换位置（拖拽的右键菜单与键盘等价操作；四个方向都有，WK5 评审 P2-1）。 */
export function shiftPane(ws: Workspace, leafId: string, side: Side): Workspace {
  const sheet = ws.sheets.find((entry) => findLeaf(entry.root, leafId) !== null);
  if (sheet === undefined) return ws;
  const other = neighbor(sheet.root, leafId, side);
  if (other === null) return ws;
  const root = moveLeaf(sheet.root, leafId, other, side);
  return root === sheet.root ? ws : { ...ws, sheets: withRoot(ws, sheet.id, root, leafId) };
}

/** 把标签页挪到 `at`（`ws.sheets` 的下标）：标签栏的顺序就是 `sheets` 的顺序，所以挪完刷新还是这个顺序。 */
export function moveSheet(ws: Workspace, sheetId: string, at: number): Workspace {
  const from = ws.sheets.findIndex((sheet) => sheet.id === sheetId);
  const to = Math.max(0, Math.min(ws.sheets.length - 1, Math.trunc(at)));
  if (from < 0 || from === to) return ws;
  const sheets = [...ws.sheets];
  const [moved] = sheets.splice(from, 1);
  if (moved === undefined) return ws;
  sheets.splice(to, 0, moved);
  return { ...ws, sheets };
}

/**
 * 把一格搬到另一个标签页里某一格的 `side` 那侧（拖标题栏）：内容键全工作区唯一，所以只搬内容、不复制。
 * 搬空的那一页直接关掉。目标页 / 目标格不存在、搬到自己身上时原样返回；跨页搬时给叶子发一个新 id
 * （`ws.seq`），免得两页里撞 id。
 */
export function movePane(ws: Workspace, leafId: string, toSheetId: string, intoLeafId: string, side: Side): Workspace {
  const from = ws.sheets.find((sheet) => findLeaf(sheet.root, leafId) !== null);
  const to = ws.sheets.find((sheet) => sheet.id === toSheetId);
  const leaf = from === undefined ? null : findLeaf(from.root, leafId);
  if (from === undefined || to === undefined || leaf === null || findLeaf(to.root, intoLeafId) === null) return ws;
  // 跨页搬的守卫放在这里而不是视图里：整页标签页不接、满 8 格的不接，否则布局会写坏进 cookie。
  if (from.id !== to.id && !canTakePane(ws, to.id)) return ws;
  if (from.id === to.id) {
    const root = moveLeaf(from.root, leafId, intoLeafId, side);
    return root === from.root ? ws : { ...ws, sheets: withRoot(ws, from.id, root, leafId) };
  }
  const moved: Leaf<Content> = { type: "leaf", id: `p${ws.seq}`, content: leaf.content };
  const targetRoot = placeBeside(to.root, intoLeafId, side, moved);
  if (targetRoot === to.root) return ws;
  const sourceRoot = removeLeaf(from.root, leafId);
  const sheets: Sheet[] = [];
  for (const sheet of ws.sheets) {
    if (sheet.id === to.id) sheets.push({ ...sheet, root: targetRoot, focus: moved.id });
    else if (sheet.id === from.id) {
      if (sourceRoot !== null) {
        const focus = sheet.focus === leafId ? (leaves(sourceRoot)[0]?.id ?? sheet.focus) : sheet.focus;
        sheets.push({ ...sheet, root: sourceRoot, focus });
      }
    } else sheets.push(sheet);
  }
  return {
    ...ws,
    sheets,
    active: to.id,
    recent: touch(ws.recent.filter((id) => id !== from.id || sourceRoot !== null), to.id),
    seq: ws.seq + 1,
  };
}

/** 这一格在哪一页（拖拽菜单要按它算邻格和相邻标签页；不在任何一页就是 `null`）。 */
export function sheetOf(ws: Workspace, leafId: string): Sheet | null {
  return ws.sheets.find((sheet) => findLeaf(sheet.root, leafId) !== null) ?? null;
}

/**
 * 这一页能不能再接一格（WK5 拖拽的守卫）：整页标签页（员工页、设置）不接，已经满 8 格的也不接。
 * 拖到标签上的视图、右键「移到上一个 / 下一个标签页」、模型里的 `movePane` 都用这一个判断——
 * 视图只负责「不显示可以放下」，真正的拒绝在模型里（不然拖错了会写进 cookie：整页标签页变成分屏、
 * 一页 9 格，刷新时那一页被丢掉）。
 */
export function canTakePane(ws: Workspace, sheetId: string): boolean {
  const sheet = ws.sheets.find((entry) => entry.id === sheetId);
  if (sheet === undefined || isPageSheet(sheet)) return false;
  return leaves(sheet.root).length < MAX_PANES;
}

/**
 * 「移到上一个 / 下一个标签页」落到哪一页（右键菜单的等价操作，WK5）：按标签栏顺序往后 / 往前找第一个
 * 还能接一格的标签页（`canTakePane`）；找不到就是 `null`（菜单置灰）。
 */
export function tabStepTarget(ws: Workspace, leafId: string, step: -1 | 1): string | null {
  const from = ws.sheets.findIndex((sheet) => findLeaf(sheet.root, leafId) !== null);
  if (from < 0) return null;
  for (let at = from + step; at >= 0 && at < ws.sheets.length; at += step) {
    const sheet = ws.sheets[at];
    if (sheet === undefined || !canTakePane(ws, sheet.id)) continue;
    return sheet.id;
  }
  return null;
}

/** 把一格挪进另一个标签页（拖到标签上、右键 / 键盘的「移到上一个 / 下一个标签页」）：放到那一页聚焦格的右边。 */
export function movePaneToSheet(ws: Workspace, leafId: string, sheetId: string): Workspace {
  const to = ws.sheets.find((sheet) => sheet.id === sheetId);
  if (to === undefined || !canTakePane(ws, sheetId)) return ws;
  return movePane(ws, leafId, sheetId, to.focus, "right");
}
