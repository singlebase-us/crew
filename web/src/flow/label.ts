// 协作图节点上的文字（DESIGN 第 24 条：title 给人看，地址不进正文）。
//
// 纯函数，不引 React：`view/FlowCanvas.tsx` 只管把这里的结果摆进节点；`make web-test` 里测。
// 地址只出现在悬浮提示和 `data-address` 里，所以这里没有任何一个函数返回地址。

import { shownName, spokenName, type Shown } from "../naming.ts";
import type { FlowNode } from "./model.ts";

function shown(node: FlowNode): Shown {
  // 根节点不是员工：只有 hc 终端名。
  if (node.kind === "root") return shownName({ title: null, staff: null, instance: node.name });
  return shownName({ title: node.title, staff: node.staff, instance: node.name });
}

/** 第一行的主名：员工节点是 title（没有就退到员工名、实例名），根节点是终端名；都没有时为 `null`。 */
export function primary(node: FlowNode): string | null {
  return shown(node).main;
}

/** 第一行主名后面的实例后缀（`senior-fe-term-view` → `term-view`），区分同一员工的多个实例。 */
export function suffix(node: FlowNode): string {
  return shown(node).suffix;
}

/** 无障碍标签和悬浮提示里的完整叫法：`高级前端工程师 (term-view)`。 */
export function spoken(node: FlowNode): string | null {
  return spokenName(shown(node));
}

/**
 * 第二行左侧的文字：员工节点是员工名（第一行已经是员工名时不重复），根节点是 hc 的 `where`。
 * 模型另由视图接在后面。
 */
export function secondary(node: FlowNode): string {
  if (node.kind === "root") return node.where ?? "";
  return shown(node).titled ? (node.staff ?? "") : "";
}
