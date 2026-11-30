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
