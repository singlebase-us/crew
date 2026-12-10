// 工作区：标签页、聚焦、内容键唯一、「打开」意图 → 新状态（PLAN §4.26）。纯数据 + 纯函数。
//
// 两类标签页：分屏标签页（一棵分屏树，叶子里放终端或协作图）与整页标签页（员工页每个员工一个、设置一个，
// 根就是那一个叶子）。打开不替换（§4.26 交互模型 v2 O1–O6）：开着就跳过去，没开就新开标签页或按位置拆一格。哪一类由根里的内容决定（`placementOf`），不另存一个字段，免得两处说法不一致。
// 例外是行菜单的「向右 / 向下分屏打开」（`OpenIntent.move`）：已开着的搬到那一侧，不跳过去（用户 2026-12-03）；
// 仍然不复制——两个 viewer 会抢 hc 的尺寸（§4.23 第 6 条）。
//
// 例外是「预览标签」（VS Code 的 `workbench.editor.enablePreview`，用户 2026-12-02）：单击打开的员工页 / 终端 /
// 协作图 / 设置先是预览（标题斜体），再打开别的就替换它（全局最多一个）；一有编辑、键盘输入、双击、固定、
// 重命名、拖动、拆格就转常驻。网页 shell 永远常驻。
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

/**
 * 标签页在内存里不设上限（交互模型 v2 S2）；cookie 只存最近用过的这么多个（`serialize.ts`）。每个分屏标签页最多 8 格。
 */
export const STORED_SHEETS = 12;
export const MAX_PANES = 8;

/** 面板或整页里放的内容。 */
export type Content =
  /** `name` 是 hc 的终端名（实例名、shell 名）：恢复布局时地址变了，按它接回（§4.26「布局持久化」）。 */
  | { kind: "term"; address: string; name: string | null }
  | { kind: "flow" }
  | { kind: "staff"; name: string }
  | { kind: "settings"; section: "terminal" | "keys" | null }
  /** 改动页：同一工作区最多一页，`pick` 是从侧栏来的单次定位意图。 */
  | { kind: "changes"; address: string; name: string | null; pick: ChangesPick | null };

export type ChangesPick =
  | { kind: "file"; path: string; staged: boolean }
  | { kind: "commit"; sha: string; path: string | null };

export type ContentKind = Content["kind"];

/** 内容键：整个工作区里每个键最多一处（同一个终端只开一次，每个员工一个员工页，设置、协作图各一个）。 */
export function contentKey(content: Content): string {
  if (content.kind === "term") return `term:${content.address}`;
  if (content.kind === "staff") return `staff:${content.name}`;
  // 改动页全工作区只有一页（用户 2026-12-09）：键不带地址，和设置、协作图一样是单例。看另一个 agent 的改动时
  // `open` 找到这一页、换成新地址（`show` / `merged`）并切到前台，不另开标签；改动页是整页内容，不会出现在分屏里。
  if (content.kind === "changes") return "changes";
  return content.kind;
}

/** `pane`：进分屏树；`sheet`：整页（员工页、设置），不分屏。 */
export function placementOf(kind: ContentKind): "pane" | "sheet" {
  return kind === "staff" || kind === "settings" || kind === "changes" ? "sheet" : "pane";
}

export interface Sheet {
  id: string;
  root: PaneNode<Content>;
  /** 这个标签页里聚焦的面板（叶子 id）。 */
  focus: string;
  /**
   * 用户起的标签名（用户 2026-12-02，照 herdr 的标签重命名）：`null` 时用自动名字（`sheetName`）。
   * 只存在 cookie 里，跟着项目根走；重启后名字还在。
   */
  title: string | null;
  /**
   * 固定在标签栏最左边（用户 2026-12-02，照 VS Code 的固定标签）：固定页排在最左一组、不能被关掉，
   * 非固定页不能排到它们前面。只存在 cookie 里。
   */
  pinned: boolean;
  /**
   * 预览标签（用户 2026-12-02，照 VS Code `workbench.editor.enablePreview`）：单击打开、还没被编辑/输入的
   * 内容，标签名用斜体；再打开别的就会替换它，全局最多一个。固定、重命名、拖动、拆格、编辑、键盘输入都把它
   * 转成常驻（`commitPreview`）。存在 cookie 里；旧布局没有这一项，一律当常驻。
   */
  preview: boolean;
}

/** 自定义标签名的最长长度：再长截断（cookie 预算有限，标签栏也放不下）。 */
export const TAB_TITLE_MAX = 40;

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
   * 要开成预览标签（单击链路：左栏行、协作图节点、搜索、地址栏 hash）。默认常驻；网页 shell 一律常驻
   * （`open` 的调用方给假）。已经开着的、放在分屏里的、放不下的都不看这个标志。
   */
  preview?: boolean;
  /**
   * 已开着就切到它所在的标签页并聚焦那一格（内容键全工作区唯一，O1；位置参数不起作用，不复制、不搬，O6），
   * 除非 `move` 为真。
   * 没开着：`tab` 新开一个只有它的标签页；`left` / `right` / `up` / `down` 把「当前或最近用过的分屏标签页」的
   * 聚焦格一分为二、新内容在那一侧——没有分屏标签页、那一页已满 8 格、或内容是整页的（员工页、设置）时也新开
   * 标签页。永远不替换已有的格子（取代 v1 的 `replace`）。
   *
   * `at` 是叶子 id（WK5 把左栏的行拖到某一格上）：拆那一格、用它所在的标签页；它不在树上时才按上面的规则找。
   */
  where: "left" | "right" | "up" | "down" | "tab";
  /**
   * 已开着时让位置参数生效：把那一格搬到 `where` 那一侧（行菜单的「向右 / 向下分屏打开」，用户 2026-12-03 报的
   * 「焦点在 A、右键 B 向右打开却只是跳过去」）。仍然不复制（O6）；跨页搬空的那页照 `movePane` 的规则关掉。
   * 放不下（整页标签页、满 8 格）或拆到自己身上时退回跳过去。`tab` 一律跳过去（「在新标签页打开」）。
   */
  move?: boolean;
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
 * 当前标签页里的终端地址（看不见的标签页不算）。前端拿它决定轮询哪些格子的目录：停放的标签页标题栏
 * 没人看，读了只是白起 `hc` 进程（PLAN §4.26 V3，评审 R3）。
 */
export function activeTerminals(ws: Workspace): string[] {
  const sheet = ws.sheets.find((entry) => entry.id === ws.active);
  if (sheet === undefined) return [];
  return leaves(sheet.root).flatMap((leaf) => (leaf.content.kind === "term" ? [leaf.content.address] : []));
}

/**
 * 上一份工作区里有、这一份里没有的内容（按内容键比）。工作区用它决定该结束谁（`PaneKind.dispose`）：
 * 会话的生命周期跟着模型走，不跟着 React 组件的挂载卸载走。
 */
export function removedContents(before: Workspace, after: Workspace): Content[] {
  const kept = new Set(contents(after).map(contentKey));
  return contents(before).filter((content) => !kept.has(contentKey(content)));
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
  if (old.kind === "changes" && next.kind === "changes" && next.name === null && old.address === next.address) return { ...next, name: old.name };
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

/** 新开一个只有这一格的标签页。不设上限，也不关别的标签页（S2，取代「满 12 个关最久没看的」）。 */
function newSheet(ws: Workspace, content: Content, preview: boolean): Workspace {
  const leaf: Leaf<Content> = { type: "leaf", id: `p${ws.seq + 1}`, content };
  const sheet: Sheet = { id: `s${ws.seq}`, root: leaf, focus: leaf.id, title: null, pinned: false, preview };
  return { sheets: [...ws.sheets, sheet], active: sheet.id, recent: touch(ws.recent, sheet.id), seq: ws.seq + 2 };
}

/**
 * 用户起的标签名：去首尾空白、换行压成空格、超长截断；空串是「回到自动名字」（`null`）。
 * 用码点截断（`[...text]`），免得把代理对劈成两半。
 */
export function cleanTitle(title: string): string | null {
  const one = title.replace(/[\r\n\t]+/g, " ").trim();
  if (one === "") return null;
  return [...one].slice(0, TAB_TITLE_MAX).join("");
}

/** 给标签页改名（用户 2026-12-02）：空名字回到自动名字。只有 `Sheet.title` 变，布局其余部分不动。改名把它转常驻。 */
export function renameSheet(ws: Workspace, sheetId: string, title: string | null): Workspace {
  const clean = title === null ? null : cleanTitle(title);
  const sheets = ws.sheets.map((sheet) => (sheet.id === sheetId ? { ...sheet, title: clean, preview: false } : sheet));
  return { ...ws, sheets };
}

/**
 * 固定 / 取消固定一个标签页（用户 2026-12-02，照 VS Code 的 `pinnedTabSizing: normal`：固定页宽度不变，
 * 只挪到最左一组）。固定页排到最左一组末尾、取消固定的页回到非固定组的开头——这样来回点图钉不会打乱
 * 用户自己排的顺序。布局其余部分（`active`、`recent`）不动。
 */
export function setPinned(ws: Workspace, sheetId: string, pinned: boolean): Workspace {
  const sheet = ws.sheets.find((entry) => entry.id === sheetId);
  if (sheet === undefined || sheet.pinned === pinned) return ws;
  const rest = ws.sheets.filter((entry) => entry.id !== sheetId);
  const updated: Sheet = { ...sheet, pinned, preview: false };
  const lastPinned = rest.reduce((at, entry, index) => (entry.pinned ? index : at), -1);
  const at = pinned ? lastPinned + 1 : rest.findIndex((entry) => !entry.pinned);
  const sheets = [...rest];
  sheets.splice(at < 0 ? sheets.length : at, 0, updated);
  return { ...ws, sheets };
}

/** 固定页的个数：固定页永远是 `sheets` 的最前面这么多个（`setPinned` 维护这个顺序）。 */
export function pinnedCount(ws: Workspace): number {
  return ws.sheets.filter((sheet) => sheet.pinned).length;
}

/**
 * 一个标签页能不能挪到第 `at` 位（拖拽、右键左移右移、`Alt+←/→` 共用）：固定页只能在固定组里排、
 * 非固定页不能排到固定页前面（用户 2026-12-02，同 VS Code）。
 */
export function canMoveSheet(ws: Workspace, sheetId: string, at: number): boolean {
  const from = ws.sheets.findIndex((sheet) => sheet.id === sheetId);
  if (from < 0) return false;
  const to = Math.max(0, Math.min(ws.sheets.length - 1, Math.trunc(at)));
  if (to === from) return false;
  const fixed = pinnedCount(ws);
  return ws.sheets[from]?.pinned === true ? to < fixed : to >= fixed;
}

/** 标签栏右键菜单（用户 2026-12-02）的三类关闭。 */
export type CloseAction = "close" | "close-others" | "close-all";

/**
 * 菜单要关哪些标签页：这一页 / 除它以外的 / 全部。关标签页只是不看内容，结束 shell 由调用方按内容决定
 * （§4.26 交互模型 v2 C1–C3）。
 *
 * 固定页一律跳过（用户 2026-12-02，同 VS Code 的「关闭其他 / 关闭全部」）：要关固定页得先取消固定，
 * 单独点它的 × 也一样（`canCloseSheet`）。含 shell 的固定页同样受保护。
 */
export function sheetsToClose(ws: Workspace, action: CloseAction, sheetId: string): string[] {
  const closable = ws.sheets.filter((sheet) => !sheet.pinned).map((sheet) => sheet.id);
  if (action === "close-all") return closable;
  const exists = ws.sheets.some((sheet) => sheet.id === sheetId);
  if (!exists) return [];
  return action === "close" ? closable.filter((id) => id === sheetId) : closable.filter((id) => id !== sheetId);
}

/** 这个标签页能不能被关掉（× 与 `Ctrl+Shift+W`）：固定页不行，要先取消固定（用户 2026-12-02）。 */
export function canCloseSheet(ws: Workspace, sheetId: string): boolean {
  const sheet = ws.sheets.find((entry) => entry.id === sheetId);
  return sheet !== undefined && !sheet.pinned;
}

/** 关闭类命令关的是哪一层：`close-tab` 关整页，`close-pane` 只关一格。 */
export type CloseTarget = { kind: "sheet"; id: string } | { kind: "leaf"; id: string };

/**
 * 关闭命令 → 关哪个东西（用户 2026-12-04）：`Ctrl+Shift+W`（`close-tab`）与标签上的 × 一样关聚焦格子所在的
 * **整个标签页**，标题栏 × / 右键「关闭面板」（`close-pane`）只关聚焦的那一格。没有聚焦的格子时 `null`。
 * 钉在模型里，所以「键位连到哪种关闭」有测试管（`close-tab targets the whole tab, close-pane keeps to the focused pane`）。
 */
export function closeTarget(ws: Workspace, command: "close-tab" | "close-pane"): CloseTarget | null {
  const at = focused(ws);
  if (at === null) return null;
  return command === "close-tab" ? { kind: "sheet", id: at.sheet.id } : { kind: "leaf", id: at.leaf.id };
}

/**
 * 关掉当前标签页之后该激活哪一页（用户 2026-12-03：「应该要跳转到他相邻的 tab」，照 VS Code）：
 * 标签栏上紧挨着的右边那一页，没有右边就左边那一页，都没有就是 `null`（空工作区）。固定页、预览页一视同仁。
 * 不按「最近用过」挑：那一页可能在标签栏的另一头，看起来就是焦点乱跳。
 */
export function neighborAfterClose(sheets: readonly Sheet[], sheetId: string): string | null {
  const at = sheets.findIndex((sheet) => sheet.id === sheetId);
  if (at < 0) return null;
  return sheets[at + 1]?.id ?? sheets[at - 1]?.id ?? null;
}

/**
 * 关掉一个标签页。关的是当前页就激活相邻的一页（`neighborAfterClose`）；关的不是当前页，当前页不变。
 * 「关闭其他 / 关闭全部」逐页调它，每一步都按此刻的标签栏挑邻居，所以批量关闭最后落在离原来的当前页
 * 最近、而且没被关掉的那一页上（右边优先）。
 */
export function closeSheet(ws: Workspace, sheetId: string): Workspace {
  const sheets = ws.sheets.filter((sheet) => sheet.id !== sheetId);
  const recent = ws.recent.filter((id) => id !== sheetId);
  if (sheets.length === ws.sheets.length) return ws;
  if (ws.active !== sheetId) return { ...ws, sheets, recent };
  const active = neighborAfterClose(ws.sheets, sheetId);
  return { ...ws, sheets, recent: active === null ? recent : touch(recent, active), active };
}

/** 工作区里唯一的预览标签页（全局最多一个）；没有就是 `null`。 */
export function previewSheet(ws: Workspace): Sheet | null {
  return ws.sheets.find((sheet) => sheet.preview) ?? null;
}

/**
 * 把预览标签转成常驻（编辑、键盘输入、双击、固定、重命名、拖动、拆格都调它）。已经不是预览就原样返回。
 * 调用方由 `PaneEnv.commitPreview` 与标签栏 / 模型自己的几个动作组成。
 */
export function commitPreview(ws: Workspace, sheetId: string): Workspace {
  const sheet = ws.sheets.find((entry) => entry.id === sheetId);
  if (sheet === undefined || !sheet.preview) return ws;
  return { ...ws, sheets: ws.sheets.map((entry) => (entry.id === sheetId ? { ...entry, preview: false } : entry)) };
}

/** 标签页 `sheetId` 里的内容换成新的（预览标签被下一条打开替换时用）：只有一个面板，焦点跟着走。 */
function replaceContentOf(ws: Workspace, sheet: Sheet, content: Content): Workspace {
  const leaf: Leaf<Content> = { type: "leaf", id: `p${ws.seq}`, content };
  return {
    ...ws,
    sheets: ws.sheets.map((entry) => (entry.id === sheet.id ? { ...entry, root: leaf, focus: leaf.id, preview: true } : entry)),
    active: sheet.id,
    recent: touch(ws.recent, sheet.id),
    seq: ws.seq + 1,
  };
}

/**
 * 分屏意图要拆哪一格（`open` 与 `moveBeside` 共用）：拖到的那一页优先；否则当前是分屏标签页就用它，再否则用最近
 * 用过的分屏标签页。没有这样的页 / 那一页的根是空的时返回 `null`。
 */
function besideTarget(ws: Workspace, at: string | undefined): Located | null {
  const wanted = at === undefined ? undefined : ws.sheets.find((sheet) => findLeaf(sheet.root, at) !== null);
  const target =
    wanted ??
    ws.recent
      .map((id) => ws.sheets.find((sheet) => sheet.id === id))
      .find((sheet): sheet is Sheet => sheet !== undefined && !isPageSheet(sheet));
  if (target === undefined) return null;
  const leaf = (at === undefined ? null : findLeaf(target.root, at)) ?? findLeaf(target.root, target.focus) ?? leaves(target.root)[0];
  if (leaf === undefined) return null;
  return { sheet: target, leaf };
}

/**
 * 「已经开着的搬到这一侧」（`OpenIntent.move`）：把那一格搬到目标页目标格的 `where` 侧，焦点跟着它；跨页搬空的
 * 那一页由 `movePane` 关掉。放不下、拆到自己身上、目标页不接时返回 `null`，由调用方退回「跳过去」。
 */
function moveBeside(ws: Workspace, existing: Located, intent: OpenIntent, side: Side): Workspace | null {
  const target = besideTarget(ws, intent.at);
  if (target === null) return null;
  if (target.sheet.id === existing.sheet.id && target.leaf.id === existing.leaf.id) return null;
  const moved = movePane(ws, existing.leaf.id, target.sheet.id, target.leaf.id, side);
  // 目标页不接（整页标签页、满 8 格）：`movePane` 原样返回，照旧跳过去。
  if (moved === ws) return null;
  const landed = locate(moved, contentKey(intent.content));
  if (landed === null) return moved;
  // 搬过去的是旧内容：名字等新版本照样要补上（`merged`）。
  const content = merged(landed.leaf.content, intent.content);
  return { ...moved, sheets: withRoot(moved, landed.sheet.id, replaceContent(landed.sheet.root, landed.leaf.id, content), landed.leaf.id) };
}

/** 打开一个内容（见 `OpenIntent.where`）。 */
export function open(ws: Workspace, intent: OpenIntent): Workspace {
  const { content } = intent;
  const existing = locate(ws, contentKey(content));
  if (existing !== null) {
    // 行菜单的「向右 / 向下分屏打开」：已开着的搬过来，而不是把焦点跳过去（用户 2026-12-03）。
    const moved = intent.move === true && intent.where !== "tab" ? moveBeside(ws, existing, intent, intent.where) : null;
    return moved ?? show(ws, existing, content);
  }
  if (placementOf(content.kind) === "sheet" || intent.where === "tab") {
    // 只有「预览打开」才换掉已有的预览位（VS Code 的预览行为，用户 2026-12-02）；
    // 网页 shell、行菜单的「在新标签页打开」这类常驻打开另起一页，预览留着等下一次单击替换。
    const preview = intent.preview === true ? previewSheet(ws) : null;
    if (preview !== null) return replaceContentOf(ws, preview, content);
    return newSheet(ws, content, intent.preview === true);
  }
  const target = besideTarget(ws, intent.at);
  if (target === null || leaves(target.sheet.root).length >= MAX_PANES) return newSheet(ws, content, false);
  const added: Leaf<Content> = { type: "leaf", id: `p${ws.seq}`, content };
  const root = placeBeside(target.sheet.root, target.leaf.id, intent.where, added);
  return {
    ...ws,
    // 拆格也算「用户动过这一页」（VS Code 同样把预览转常驻）。
    sheets: withRoot(commitPreview(ws, target.sheet.id), target.sheet.id, root, added.id),
    active: target.sheet.id,
    recent: touch(ws.recent, target.sheet.id),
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
 * 标签页叫什么（S1）：左上第一格的内容（分屏树里先序的第一个叶子；整页标签页就是那一个叶子），以及这一页
 * 另外还有几格。名字不跟着聚焦变：点一下别的格子，标签不改名。名字怎么取由调用方给，视图层不认员工和终端。
 */
export function sheetContent(sheet: Sheet): { content: Content; others: number } | null {
  const all = leaves(sheet.root);
  const first = all[0];
  return first === undefined ? null : { content: first.content, others: all.length - 1 };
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
 * 标签栏上相邻的那一页（`closeSheet`）。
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
  return root === sheet.root
    ? ws
    : { ...ws, sheets: withRoot(commitPreview(ws, sheet.id), sheet.id, root, leafId) };
}

/** 把标签页挪到 `at`（`ws.sheets` 的下标）：标签栏的顺序就是 `sheets` 的顺序，所以挪完刷新还是这个顺序。 */
export function moveSheet(ws: Workspace, sheetId: string, at: number): Workspace {
  const from = ws.sheets.findIndex((sheet) => sheet.id === sheetId);
  const to = Math.max(0, Math.min(ws.sheets.length - 1, Math.trunc(at)));
  // 固定页与非固定页不能互相跨过去（用户 2026-12-02）：拖错、右键点错都当没发生，cookie 不写坏。
  if (!canMoveSheet(ws, sheetId, to)) return ws;
  const movedSheet = ws.sheets[from];
  if (movedSheet === undefined) return ws;
  const sheets = [...ws.sheets];
  // 拖动重排把它转常驻（VS Code 同样）。
  sheets[from] = { ...movedSheet, preview: false };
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
    return root === from.root
      ? ws
      : { ...ws, sheets: withRoot(commitPreview(ws, from.id), from.id, root, leafId) };
  }
  const moved: Leaf<Content> = { type: "leaf", id: `p${ws.seq}`, content: leaf.content };
  const targetRoot = placeBeside(to.root, intoLeafId, side, moved);
  if (targetRoot === to.root) return ws;
  const sourceRoot = removeLeaf(from.root, leafId);
  const base = commitPreview(ws, from.id);
  const sheets: Sheet[] = [];
  for (const sheet of base.sheets) {
    if (sheet.id === to.id) sheets.push({ ...sheet, root: targetRoot, focus: moved.id, preview: false });
    else if (sheet.id === from.id) {
      if (sourceRoot !== null) {
        const focus = sheet.focus === leafId ? (leaves(sourceRoot)[0]?.id ?? sheet.focus) : sheet.focus;
        sheets.push({ ...sheet, root: sourceRoot, focus });
      }
    } else sheets.push(sheet);
  }
  return {
    ...base,
    sheets,
    active: to.id,
    recent: touch(base.recent.filter((id) => id !== from.id || sourceRoot !== null), to.id),
    seq: base.seq + 1,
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
