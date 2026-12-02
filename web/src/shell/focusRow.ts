// 左栏哪个行跟着工作区的焦点亮（用户 2026-12-02）：「当我点员工档案的时候，这个档案会被圈住，
// 但当我点实例或者 shell 的时候却没有被圈住。这个圈也不会在 tab/pane 更换 focus」。
//
// 规则照 VS Code 资源管理器的「跟随活动编辑器」（设置项 `explorer.autoReveal`，默认开：打开一个
// 编辑器时资源管理器里对应的文件被选中并滚进视野）：聚焦的格子是什么，就圈左栏里对应的那一行，
// 并把行滚到可见。员工页 → 员工行；终端（实例 / 组头 / 网页 shell）→ 按地址找那一行；
// 协作图、设置没有对应的行，就不圈。
//
// 判断写成纯函数（`focusRow` / `rowSelector` / `revealKeys`），`focusRow.test.ts` 直接测；
// 组件只负责按结果加 `sel` 类、展开折叠的父项、滚动。

import type { InstanceGroup, InstanceNode } from "../api/types";
import type { Content } from "../workspace/model/sheets";

/** 左栏里能被圈住的一行：员工行按名字，终端行按地址（实例、组头、shell 都是终端行）。 */
export type RowKey =
  | { readonly kind: "staff"; readonly name: string }
  | { readonly kind: "term"; readonly address: string };

/**
 * 工作区当前聚焦的内容 → 左栏该圈哪一行。
 * `null`：没有对应的行（协作图、设置），左栏不圈。
 */
export function focusRow(content: Content | null): RowKey | null {
  if (content === null) return null;
  if (content.kind === "staff") return { kind: "staff", name: content.name };
  if (content.kind === "term") return { kind: "term", address: content.address };
  return null;
}

/** 行键的唯一字符串：给 `useEffect` 依赖与「焦点换没换行」的判断用。 */
export function rowKey(row: RowKey | null): string | null {
  if (row === null) return null;
  return row.kind === "staff" ? `staff:${row.name}` : `term:${row.address}`;
}

/** 属性值放进选择器：只可能是员工名或终端地址，转义掉引号与反斜杠就够。 */
function quoted(value: string): string {
  return `"${value.replace(/\\/gu, "\\\\").replace(/"/gu, '\\"')}"`;
}

/** 行在 DOM 里的选择器（数据属性见 `Instances.tsx` / `StaffList.tsx`）。 */
export function rowSelector(row: RowKey): string {
  return row.kind === "staff"
    ? `#staff .row[data-name=${quoted(row.name)}]`
    : `#aside .row[data-address=${quoted(row.address)}]`;
}

/** 组头（`Instances.tsx` 里那一行）的折叠键。 */
export function groupKeyOf(parent: { address: string } | null): string {
  return `g:${parent === null ? "-" : parent.address}`;
}

/**
 * 要看见这个地址，需要展开的折叠键（`Instances.tsx` 的 `useCollapsed`）：整栏 `sec`、组头
 * `g:<父地址>`、祖先节点 `n:<地址>`；网页 shell 在 `shells` 一栏里。
 *
 * 折叠着的行根本不在 DOM 里，不展开就既滚不到也圈不出来。地址不在这棵树里、也不是 shell 时
 * 返回空数组（没有可展开的，也没有可圈的行）。
 */
export function revealKeys(
  tree: readonly InstanceGroup[],
  address: string,
  shells: ReadonlySet<string>,
): string[] {
  if (shells.has(address)) return ["shells"];
  for (const group of tree) {
    if (group.parent !== null && group.parent.address === address) return ["sec"];
    const path = nodePath(group.children, address);
    // 整棵树只有一个没有父终端的组时，`Instances.tsx` 直接画它的孩子，没有 `g:` 那一层。
    if (path !== null) {
      const head = group.parent === null ? ["sec"] : ["sec", groupKeyOf(group.parent)];
      return [...head, ...path.map((ancestor) => `n:${ancestor}`)];
    }
  }
  return [];
}

/** 从这层往下找：找到就返回目标的祖先地址（外到内，不含目标自己），没找到是 `null`。 */
function nodePath(nodes: readonly InstanceNode[], address: string): string[] | null {
  for (const node of nodes) {
    if (node.address === address) return [];
    const inner = nodePath(node.children, address);
    if (inner !== null) return [node.address, ...inner];
  }
  return null;
}
