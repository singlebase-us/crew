// 行菜单和「结束一个终端会连带结束哪几个」（PLAN §4.8 / §4.23 第 16 项）。
//
// 左栏的行和协作图上的节点弹同一个菜单（用户 2026-11-30 追加 A：协作图里的右键也要生效），
// 所以菜单项在这里生成一份，两边都用它，不各写一套。
//
// 结束终端不弹确认（用户 2026-11-30 12:34：直接退出就好），但 hc 默认 `die_with_parent`，结束父
// 终端会连带结束下级——「退出后要不要离开终端页」得按整棵子树判断，这里也算出来。

import type { MenuItem } from "./widgets/ContextMenu";

export interface RowTarget {
  /** 认得出的员工名；`null` 表示认不出（例如 Commander 的上级终端）。 */
  staff: string | null;
  /** 能结束的终端地址；`null` 表示已经不在（`present === false` 的组头 / 节点）。 */
  address: string | null;
}

export interface RowActions {
  openProfile: (staff: string) => void;
  end: (address: string) => void;
  /** 在分屏标签页里新开一个标签页打开这个终端（PLAN §4.26「左栏」）；不给就没有这一项。 */
  openTab?: (address: string) => void;
  /** 向右 / 向下分屏打开这个终端（PLAN §4.26「左栏」）；不给就没有这两项（协作图的节点）。 */
  split?: (address: string, where: "right" | "down") => void;
  /** 改这一行的显示名（`crew.alias` label）；不给就没有这一项。 */
  rename?: (address: string) => void;
  /** 打开这个实例 worktree 的整页改动页（crew-rs#327）；不给（不是带 worktree 的实例）就没有这一项。 */
  changes?: (address: string) => void;
}

/**
 * 「打开档案」（认得出员工时）、「Changes」（有在线地址且给了 `changes` 时）、「新标签页打开」（有在线地址且给了 `openTab` 时）、「向右分屏打开」
 * 「向下分屏打开」（有在线地址且给了 `split` 时）、「重命名」（有在线地址且给了 `rename` 时）、
 * 「退出」（有在线地址时）；都没有就是空数组，不弹菜单。
 */
export function rowMenuItems(target: RowTarget, actions: RowActions): MenuItem[] {
  const items: MenuItem[] = [];
  const staff = target.staff;
  if (staff !== null) {
    items.push({ id: "profile", label: "Open profile", onSelect: () => actions.openProfile(staff) });
  }
  const address = target.address;
  const changes = actions.changes;
  if (address !== null && changes !== undefined) {
    items.push({ id: "changes", label: "Changes", onSelect: () => changes(address) });
  }
  const openTab = actions.openTab;
  if (address !== null && openTab !== undefined) {
    items.push({ id: "open-tab", label: "Open in a new tab", onSelect: () => openTab(address) });
  }
  const split = actions.split;
  if (address !== null && split !== undefined) {
    items.push({ id: "split-right", label: "Open to the right", onSelect: () => split(address, "right") });
    items.push({ id: "split-down", label: "Open below", onSelect: () => split(address, "down") });
  }
  const rename = actions.rename;
  if (address !== null && rename !== undefined) {
    items.push({ id: "rename", label: "Rename", onSelect: () => rename(address) });
  }
  if (address !== null) {
    items.push({ id: "stop", label: "End terminal", danger: true, onSelect: () => actions.end(address) });
  }
  return items;
}

interface TreeLike {
  address: string;
  children: readonly TreeLike[];
}

function subtree(node: TreeLike): string[] {
  return [node.address, ...node.children.flatMap(subtree)];
}

function find(node: TreeLike, address: string): string[] | null {
  if (node.address === address) return subtree(node);
  for (const child of node.children) {
    const hit = find(child, address);
    if (hit !== null) return hit;
  }
  return null;
}

/** `/api/instances` 的树：结束 `address` 会结束它自己和所有下级。找不到就只算它自己。 */
export function endingWith(address: string, roots: readonly TreeLike[]): string[] {
  for (const root of roots) {
    const hit = find(root, address);
    if (hit !== null) return hit;
  }
  return [address];
}

/** 扁平的节点表（协作图的 `FlowNode`）：沿 `parent` 往下找，自己 + 所有下级。 */
export function endingWithParents(
  address: string,
  nodes: readonly { address: string; parent: string | null }[],
): string[] {
  const ended = [address];
  // 边找边加：新加进来的节点自己的下级也要算，所以用下标而不是迭代器。
  for (let at = 0; at < ended.length; at += 1) {
    const current = ended[at];
    for (const node of nodes) {
      if (node.parent === current && !ended.includes(node.address)) ended.push(node.address);
    }
  }
  return ended;
}
