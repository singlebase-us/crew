// 在岗实例行尾的状态图标（用户 2026-11-30：行里不再写状态文字，只留图标）。
//
// 字形和协作图（`flow/view/FlowCanvas.tsx` 的 STATUS_GLYPH）一致，颜色用 `app.css` 的 `.st.*`；
// 状态文字进图标的 `title` / `aria-label`，所以映射放在这里才能单独测。

import type { Msg } from "../i18n/core";

export type InstStatus = "working" | "idle" | "blocked" | "done";

export interface StatusIcon {
  glyph: string;
  /** `app.css` 里 `.st.<cls>` 的颜色类。 */
  cls: "w" | "i" | "b" | "d";
  /** 悬停提示和读屏用的词条。 */
  label: Msg;
}

const STATUS: Record<InstStatus, StatusIcon> = {
  working: { glyph: "●", cls: "w", label: "working" },
  idle: { glyph: "◐", cls: "i", label: "idle" },
  blocked: { glyph: "▲", cls: "b", label: "blocked" },
  done: { glyph: "✓", cls: "d", label: "done" },
};

/** hc 的 `status` 取不到时的兜底 = 不认得的状态；`/api/instances` 的 `status` / `state` 都可能缺。 */
const UNKNOWN: StatusIcon = { glyph: "·", cls: "i", label: "Status unknown" };

/** hc 的 status / state 原值 → 行尾图标。不认得的取值照实写进提示（和协作图一致），不猜。 */
export function statusIconOf(raw: string | null | undefined): StatusIcon {
  if (raw === null || raw === undefined || raw === "") return UNKNOWN;
  const known = (STATUS as Record<string, StatusIcon | undefined>)[raw];
  return known ?? { glyph: "·", cls: "i", label: raw };
}
