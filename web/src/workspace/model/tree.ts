// 分屏树（PLAN §4.26）：叶子是面板，内部节点把一块区域向右（`r`）或向下（`c`）一分为二。
// 纯数据 + 纯函数；不 import React、DOM、api，也不 import `model/` 以外的任何文件（arch.test.ts 检查）。
//
// WK1 只有一个面板，用到的是查找与替换；拆分、比例、矩形、邻居随 WK2 加在这里。

export interface Leaf<C> {
  type: "leaf";
  /** 面板 id，在整个工作区里唯一；换内容时不变（视图按它保留同一个挂载点，换终端不闪）。 */
  id: string;
  content: C;
}

export interface Split<C> {
  type: "split";
  /** `r`：a 在左、b 在右；`c`：a 在上、b 在下。 */
  dir: "r" | "c";
  /** a 占的比例，0.1–0.9。 */
  ratio: number;
  a: PaneNode<C>;
  b: PaneNode<C>;
}

export type PaneNode<C> = Leaf<C> | Split<C>;

/** 全部叶子，从左到右、从上到下。 */
export function leaves<C>(node: PaneNode<C>): Leaf<C>[] {
  return node.type === "leaf" ? [node] : [...leaves(node.a), ...leaves(node.b)];
}

export function findLeaf<C>(node: PaneNode<C>, id: string): Leaf<C> | null {
  return leaves(node).find((leaf) => leaf.id === id) ?? null;
}

/**
 * 第 `index` 个叶子（从 1 数），顺序同 `leaves`（从左到右、从上到下）：`Ctrl+1…8` 用它，照 VS Code
 * 的 `workbench.action.focusNthEditorGroup`。越界返回 null。
 */
export function leafAt<C>(node: PaneNode<C>, index: number): Leaf<C> | null {
  return leaves(node)[index - 1] ?? null;
}

/** 换掉某个叶子的内容（id 不变）；没有这个叶子时原样返回。 */
export function replaceContent<C>(node: PaneNode<C>, id: string, content: C): PaneNode<C> {
  if (node.type === "leaf") return node.id === id ? { ...node, content } : node;
  const a = replaceContent(node.a, id, content);
  const b = replaceContent(node.b, id, content);
  return a === node.a && b === node.b ? node : { ...node, a, b };
}

/**
 * 去掉一个叶子，兄弟补上它父节点的位置；`heir` 是补位那棵子树的第一个叶子（焦点交给它，评审 A4）。
 * 去掉的是唯一的叶子时 `root` 为 `null`；没有这个叶子时原样返回、`heir` 为 `null`。
 */
export function removeLeafWithHeir<C>(node: PaneNode<C>, id: string): { root: PaneNode<C> | null; heir: string | null } {
  if (node.type === "leaf") return { root: node.id === id ? null : node, heir: null };
  const a = removeLeafWithHeir(node.a, id);
  if (a.root === null) return { root: node.b, heir: leaves(node.b)[0]?.id ?? null };
  const b = removeLeafWithHeir(node.b, id);
  if (b.root === null) return { root: node.a, heir: leaves(node.a)[0]?.id ?? null };
  if (a.root === node.a && b.root === node.b) return { root: node, heir: null };
  return { root: { ...node, a: a.root, b: b.root }, heir: a.heir ?? b.heir };
}

/** 去掉一个叶子，兄弟补上它父节点的位置；去掉的是唯一的叶子时返回 `null`。 */
export function removeLeaf<C>(node: PaneNode<C>, id: string): PaneNode<C> | null {
  if (node.type === "leaf") return node.id === id ? null : node;
  const a = removeLeaf(node.a, id);
  const b = removeLeaf(node.b, id);
  if (a === null) return b;
  if (b === null) return a;
  return a === node.a && b === node.b ? node : { ...node, a, b };
}

/**
 * 只留这组叶子，其它摘掉（兄弟补位、都摘掉时为 `null`）。cookie 恢复时用它把一页截到能要的格子，
 * 而不是整页丢掉（WK5 评审：一页 9 格时丢掉那一页会把只有一页的工作区清空）。
 */
export function keepLeaves<C>(node: PaneNode<C>, keep: ReadonlySet<string>): PaneNode<C> | null {
  if (node.type === "leaf") return keep.has(node.id) ? node : null;
  const a = keepLeaves(node.a, keep);
  const b = keepLeaves(node.b, keep);
  if (a === null) return b;
  if (b === null) return a;
  return a === node.a && b === node.b ? node : { ...node, a, b };
}

// ---- 拆分、比例、矩形、邻居（WK2 阶段 B）----

/** `"a" | "b"` 的序列：从根走到某个拆分节点的路径（分隔条用它说「改哪一个」）。 */
export type SplitPath = readonly ("a" | "b")[];

export const MIN_RATIO = 0.1;
export const MAX_RATIO = 0.9;

/** 比例夹取：`[max(0.1, min), min(0.9, 1 − min)]`；`min` 是视图按像素算出的下限，下限大到两边放不下时取 0.5。 */
export function clampRatio(ratio: number, min = 0): number {
  const low = Math.max(MIN_RATIO, min);
  const high = Math.min(MAX_RATIO, 1 - min);
  if (!Number.isFinite(ratio)) return 0.5;
  if (low > high) return 0.5;
  return Math.min(high, Math.max(low, ratio));
}

/**
 * 把叶子 `id` 一分为二：`dir` 为 `r` 时新叶子在右，为 `c` 时在下；各占一半。没有这个叶子时原样返回。
 */
export function splitLeaf<C>(node: PaneNode<C>, id: string, dir: "r" | "c", leaf: Leaf<C>): PaneNode<C> {
  if (node.type === "leaf") return node.id === id ? { type: "split", dir, ratio: 0.5, a: node, b: leaf } : node;
  const a = splitLeaf(node.a, id, dir, leaf);
  const b = splitLeaf(node.b, id, dir, leaf);
  return a === node.a && b === node.b ? node : { ...node, a, b };
}

/** 改某个拆分节点的比例（夹过）；路径不指向拆分节点时原样返回。 */
export function setRatio<C>(node: PaneNode<C>, path: SplitPath, ratio: number, min = 0): PaneNode<C> {
  if (node.type === "leaf") return node;
  const [step, ...rest] = path;
  if (step === undefined) {
    const next = clampRatio(ratio, min);
    return next === node.ratio ? node : { ...node, ratio: next };
  }
  const child = setRatio(node[step], rest, ratio, min);
  return child === node[step] ? node : { ...node, [step]: child };
}

/** 一个矩形，按整块的比例（0–1）。 */
export interface Rect {
  x: number;
  y: number;
  w: number;
  h: number;
}

const WHOLE: Rect = { x: 0, y: 0, w: 1, h: 1 };

function halves(dir: "r" | "c", ratio: number, box: Rect): [Rect, Rect] {
  if (dir === "r") {
    const w = box.w * ratio;
    return [
      { ...box, w },
      { ...box, x: box.x + w, w: box.w - w },
    ];
  }
  const h = box.h * ratio;
  return [
    { ...box, h },
    { ...box, y: box.y + h, h: box.h - h },
  ];
}

/** 每个叶子占的矩形（相对整块）。面积之和等于整块。 */
export function rects<C>(node: PaneNode<C>, box: Rect = WHOLE): { id: string; rect: Rect }[] {
  if (node.type === "leaf") return [{ id: node.id, rect: box }];
  const [a, b] = halves(node.dir, node.ratio, box);
  return [...rects(node.a, a), ...rects(node.b, b)];
}

/** 每个拆分节点：路径、方向、比例、它整块的矩形（分隔条画在 `a` 和 `b` 的交界上）。 */
export function splits<C>(
  node: PaneNode<C>,
  box: Rect = WHOLE,
  path: SplitPath = [],
): { path: SplitPath; dir: "r" | "c"; ratio: number; box: Rect }[] {
  if (node.type === "leaf") return [];
  const [a, b] = halves(node.dir, node.ratio, box);
  return [{ path, dir: node.dir, ratio: node.ratio, box }, ...splits(node.a, a, [...path, "a"]), ...splits(node.b, b, [...path, "b"])];
}

const EPS = 1e-9;

/**
 * 某个叶子在某个方向上的邻居：贴着它那条边、并且在那条边上重叠最多的叶子；没有时为 `null`。
 */
export function neighbor<C>(node: PaneNode<C>, id: string, side: "left" | "right" | "up" | "down"): string | null {
  const all = rects(node);
  const me = all.find((entry) => entry.id === id)?.rect;
  if (me === undefined) return null;
  let best: { id: string; overlap: number } | null = null;
  for (const { id: other, rect } of all) {
    if (other === id) continue;
    const touches =
      side === "left"
        ? Math.abs(rect.x + rect.w - me.x) < EPS
        : side === "right"
          ? Math.abs(me.x + me.w - rect.x) < EPS
          : side === "up"
            ? Math.abs(rect.y + rect.h - me.y) < EPS
            : Math.abs(me.y + me.h - rect.y) < EPS;
    if (!touches) continue;
    const overlap =
      side === "left" || side === "right"
        ? Math.min(me.y + me.h, rect.y + rect.h) - Math.max(me.y, rect.y)
        : Math.min(me.x + me.w, rect.x + rect.w) - Math.max(me.x, rect.x);
    if (overlap > EPS && (best === null || overlap > best.overlap)) best = { id: other, overlap };
  }
  return best?.id ?? null;
}

// ---- 换位置（WK5 拖拽）----

/** 相对某一格的方向：拖到它的左边 / 右边 / 上面 / 下面（`left` / `right` 左右分，`up` / `down` 上下分）。 */
export type Side = "left" | "right" | "up" | "down";

/** 这个方向是左右分还是上下分。 */
export function splitDirection(side: Side): "r" | "c" {
  return side === "left" || side === "right" ? "r" : "c";
}

/** 在这个方向上，搬过去的那一格是不是排在前（左 / 上）。 */
export function landsFirst(side: Side): boolean {
  return side === "left" || side === "up";
}

/** 把 `leaf` 放到 `into` 的 `side` 那侧：`into` 一分为二，比例各半，`leaf` 在前或后由方向决定。 */
export function placeBeside<C>(node: PaneNode<C>, into: string, side: Side, leaf: Leaf<C>): PaneNode<C> {
  if (node.type === "leaf") {
    if (node.id !== into) return node;
    const dir = splitDirection(side);
    return landsFirst(side)
      ? { type: "split", dir, ratio: 0.5, a: leaf, b: node }
      : { type: "split", dir, ratio: 0.5, a: node, b: leaf };
  }
  const a = placeBeside(node.a, into, side, leaf);
  const b = placeBeside(node.b, into, side, leaf);
  return a === node.a && b === node.b ? node : { ...node, a, b };
}

/**
 * 把叶子 `id` 搬到叶子 `into` 的 `side` 那侧（WK5 把面板拖到另一格上）。先把它从树上摘下来（兄弟补位），
 * 再放到目标旁边：目标本来就是它、目标不在树上、或者摘完只剩它自己时原样返回。
 *
 * 叶子的 id 不变，所以搬完还是同一个面板（视图按 id 保留挂载点，终端不重建）。
 */
export function moveLeaf<C>(node: PaneNode<C>, id: string, into: string, side: Side): PaneNode<C> {
  if (id === into) return node;
  const moving = findLeaf(node, id);
  if (moving === null || findLeaf(node, into) === null) return node;
  const without = removeLeaf(node, id);
  if (without === null) return node;
  return placeBeside(without, into, side, moving);
}
