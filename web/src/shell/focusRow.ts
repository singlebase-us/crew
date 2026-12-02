// 左栏哪个行跟着工作区的焦点亮（用户 2026-12-02）：「当我点员工档案的时候，这个档案会被圈住，
// 但当我点实例或者 shell 的时候却没有被圈住。这个圈也不会在 tab/pane 更换 focus」。
//
// 规则照 VS Code 资源管理器的「跟随活动编辑器」（设置项 `explorer.autoReveal`，默认开：打开一个
// 编辑器时资源管理器里对应的文件被选中并滚进视野）：聚焦的格子是什么，就圈左栏里对应的那一行，
// 并把行滚到可见。员工页 → 员工行；终端（实例 / 组头 / 网页 shell）→ 按地址找那一行；
// 协作图、设置没有对应的行，就不圈。
//
// 全局只能有一行被圈（用户 2026-12-02「focus同一时间只能有一个」）：同一地址既是实例又是
// 组头 / shell 时按 `instance > group > shell` 取一行；`j` / `k` 的高亮在时压过这里（`App`
// 传进来的 `focusPlace` 为 `null`），两者不会同时亮。
//
// 判断写成纯函数（`termPlace` / `focusRow` / `sidebarRows` / `rowSelector` / `revealKeys`），
// `focusRow.test.ts` 直接测；组件只负责按结果加 `sel` 类、展开折叠的父项、滚动。

import type { InstanceGroup, InstanceNode, Instances } from "../api/types";
import type { Content } from "../workspace/model/sheets";

/** 终端行在左栏的哪一节：实例行（在岗树）、组头行、Shell 行。 */
export type TermPlace = "instance" | "group" | "shell";

/** 左栏里能被圈住的一行：员工行按名字，终端行按地址（实例、组头、shell 都是终端行）。 */
export type RowKey =
  | { readonly kind: "staff"; readonly name: string }
  | { readonly kind: "term"; readonly address: string; readonly place: TermPlace };

/** 左栏这一轮渲染出来的行（与 `Instances.tsx` 同一份数据）：哪些地址是实例 / 组头 / shell。 */
export interface SidebarRows {
  readonly instances: ReadonlySet<string>;
  readonly groups: ReadonlySet<string>;
  readonly shells: ReadonlySet<string>;
}

/** 地址同时出现在几节里时该圈哪一行：实例 > 组头 > Shell（用户 2026-12-02：全局只圈一行）。 */
export function termPlace(address: string, rows: SidebarRows): TermPlace | null {
  if (rows.instances.has(address)) return "instance";
  if (rows.groups.has(address)) return "group";
  if (rows.shells.has(address)) return "shell";
  return null;
}

/**
 * 左栏渲染用的行分布：有 `tree` 时实例行是树里的节点、组头是每组的 `parent`；没有 `tree` 时
 * （WB1 之前的 serve）是平铺的 `terminals`。`shells` 由调用方给（它可能是「刚在网页里开出来、
 * `/api/instances` 还没列出来」的补集）。
 */
export function sidebarRows(instances: Instances | null, shells: ReadonlySet<string>): SidebarRows {
  const rowInstances = new Set<string>();
  const groups = new Set<string>();
  if (instances !== null) {
    if (instances.tree.length === 0) {
      for (const terminal of instances.terminals) rowInstances.add(terminal.address);
    } else {
      const walk = (nodes: readonly InstanceNode[]): void => {
        for (const node of nodes) {
          rowInstances.add(node.address);
          walk(node.children);
        }
      };
      for (const group of instances.tree) {
        if (group.parent !== null) groups.add(group.parent.address);
        walk(group.children);
      }
    }
  }
  return { instances: rowInstances, groups, shells };
}

/**
 * 工作区当前聚焦的内容 → 左栏该圈哪一行（唯一一行）。
 * `null`：没有对应的行（协作图、设置、左栏没列出来的终端），左栏不圈。
 */
export function focusRow(content: Content | null, rows: SidebarRows): RowKey | null {
  if (content === null) return null;
  if (content.kind === "staff") return { kind: "staff", name: content.name };
  if (content.kind === "term") {
    const place = termPlace(content.address, rows);
    return place === null ? null : { kind: "term", address: content.address, place };
  }
  return null;
}

/** 行键的唯一字符串：给 `useEffect` 依赖与「焦点换没换行」的判断用。 */
export function rowKey(row: RowKey | null): string | null {
  if (row === null) return null;
  return row.kind === "staff" ? `staff:${row.name}` : `term:${row.place}:${row.address}`;
}

/** 属性值放进选择器：只可能是员工名或终端地址，转义掉引号与反斜杠就够。 */
function quoted(value: string): string {
  return `"${value.replace(/\\/gu, "\\\\").replace(/"/gu, '\\"')}"`;
}

/**
 * 终端行的选择器（数据属性见 `Instances.tsx`）：同一地址同时出现在两节里时选第一个——实例、
 * 组头在 Shell 一栏之前，正好与 `termPlace` 的优先级一致。
 */
export function addressSelector(address: string): string {
  return `#aside .row[data-address=${quoted(address)}]`;
}

/**
 * 行在 DOM 里的选择器（员工行见 `StaffList.tsx`）。终端行带上 `place` 限定到那一节：同一地址既
 * 是组头又是 Shell 行时，键盘焦点要落在被圈住的那一行上，不能落到另一节里同地址的行。
 */
export function rowSelector(row: RowKey): string {
  if (row.kind === "staff") return `#staff .row[data-name=${quoted(row.name)}]`;
  const scope = row.place === "shell" ? "#shells" : "#instances";
  const cls = row.place === "instance" ? ".inst" : row.place === "group" ? ".grp" : "";
  return `${scope} .row${cls}[data-address=${quoted(row.address)}]`;
}

/**
 * 内容换了之后键盘焦点该去哪（2026-12-02 复审 2-1 / 2-2）。
 *
 * - 指针触发的更换（点行、点标签）：焦点进内容，左栏只留选中样式，不留橙圈。
 * - 用户刚点名新开出来的内容（`Ctrl+Shift+T` / 「+」/ 分屏的新 shell）：焦点进内容。照 VS Code，
 *   新终端自己拿焦点——它和「切到已有内容」不是一回事，键盘也照进（`openedContent`）。
 * - 键盘触发的更换（Ctrl+Tab 切标签、Enter 打开）：焦点留在左栏那一行上，Tab 还能继续走。
 *   送进 xterm 的话 `Tab` 会作为 0x09 发给程序，只用键盘的人出不来（WCAG 2.1.2）。
 * - 焦点不在左栏的行上（搜索框、按钮、内容区）：什么都不做。终端退出、地址变化这类非用户
 *   操作引起的更换，不能把正在搜索框里打字的焦点抢走。
 * `pointer` / `focusWasInRow` 来自 `keys/inputModality.ts`（按下那一刻记下的，见复审 2-4）。
 */
export type SidebarFocus = "content" | "row" | null;

export function sidebarFocusAfterChange(input: {
  readonly pointer: boolean;
  /** 按下那一刻焦点在不在左栏的行上（不是换完内容之后再看，新挂载的终端会先抢焦点）。 */
  readonly focusWasInRow: boolean;
  readonly hasRow: boolean;
  /** 这次换的是用户刚点名新开的内容（新 shell）：焦点进内容，不看指针 / 键盘与原本的焦点位置。 */
  readonly openedContent: boolean;
}): SidebarFocus {
  if (input.openedContent) return "content";
  if (!input.focusWasInRow) return null;
  if (input.pointer) return "content";
  return input.hasRow ? "row" : null;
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
