// 在岗实例行尾的状态图标（用户 2026-11-30：行里不再写状态文字，只留图标）。
//
// 图标由 `widgets/statusGlyph.tsx` 画（左栏、面板标题栏、协作图三处同一个状态要长得一样），
// 颜色用 `app.css` 的 `.st.*`；状态文字进图标的 `title` / `aria-label`，所以映射放在这里才能单独测。

import type { Msg } from "../i18n/core";
import type { StatusName } from "../widgets/statusGlyph.tsx";

export type InstStatus = "working" | "idle" | "blocked" | "error" | "done";

export interface StatusIcon {
  name: StatusName;
  /** `app.css` 里 `.st.<cls>` 的颜色类。 */
  cls: "w" | "i" | "b" | "d";
  /** 悬停提示和读屏用的词条。 */
  label: Msg;
}

const STATUS: Record<InstStatus, StatusIcon> = {
  working: { name: "working", cls: "w", label: "working" },
  idle: { name: "idle", cls: "i", label: "idle" },
  blocked: { name: "blocked", cls: "b", label: "blocked" },
  // hc 的 7501 状态词 `error`（API 出错、网络中断等）：和 blocked 一样是在等人处理，画同一个三角形，
  // 提示里写 error（用户 2026-12-08；herdr-app `docs/labels.md`：「blocked or error: needs you」）。
  error: { name: "blocked", cls: "b", label: "error" },
  done: { name: "done", cls: "d", label: "done" },
};

/** hc 的 `status` 取不到时的兜底 = 不认得的状态；`/api/instances` 的 `status` / `state` 都可能缺。 */
const UNKNOWN: StatusIcon = { name: "unknown", cls: "i", label: "Status unknown" };

/** hc 的 status / state 原值 → 行尾图标。不认得的取值照实写进提示（和协作图一致），不猜。 */
export function statusIconOf(raw: string | null | undefined): StatusIcon {
  if (raw === null || raw === undefined || raw === "") return UNKNOWN;
  const known = (STATUS as Record<string, StatusIcon | undefined>)[raw];
  return known ?? { name: "unknown", cls: "i", label: raw };
}

/** 自身不在工作、但下级在工作时的图标：字形和颜色同 working，提示里说明是下级在工作。 */
const REPORTS_WORKING: StatusIcon = { name: "working", cls: "w", label: "working (reports are working)" };

/**
 * 有下级的行（组头、树的中间节点）显示的图标（用户 2026-12-07：下级在工作时上级不该打勾）。
 *
 * `descendants` 是全部后代（多层汇报树都算）的 status / state 原值。自身不是 working、且有后代
 * working 时显示 working；自身 blocked / error 时不覆盖：两者都在等人处理，换成 working 用户就看不到了。
 */
export function statusIconWithReports(
  own: string | null | undefined,
  descendants: readonly (string | null | undefined)[],
): StatusIcon {
  if (own !== "working" && own !== "blocked" && own !== "error" && descendants.includes("working")) return REPORTS_WORKING;
  return statusIconOf(own);
}

/** 只看地址和下级的树节点（`InstanceNode` 满足它）。 */
export interface StatusTreeNode {
  address: string;
  children: readonly StatusTreeNode[];
}

/** 树里全部后代的状态原值（深度优先）；`statusOf` 按地址取 hc 的 status / state。 */
export function descendantStatuses(
  nodes: readonly StatusTreeNode[],
  statusOf: (address: string) => string | null | undefined,
): (string | null | undefined)[] {
  return nodes.flatMap((node) => [statusOf(node.address), ...descendantStatuses(node.children, statusOf)]);
}
