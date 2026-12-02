// 保存 PROFILE.md 后的提示：档案里又抄了 profile.toml 的字段（DESIGN 第 30 条）。
//
// 只提示、不拒绝（规则由用户定）：结构化配置只有 profile.toml 一个来源，抄一份以后就会漂移。
// 这里把行号压成一段，最多列 5 个，剩下的用「…」带过——具体哪几行由 `crew lint` 展开。

import type { DocWarning } from "../api/types.ts";

/** 提示里的行号列表；没有提示时 `null`。 */
export function driftLines(warnings: readonly DocWarning[]): string | null {
  if (warnings.length === 0) return null;
  const shown = warnings.slice(0, 5).map((warning) => String(warning.line));
  return warnings.length > shown.length ? `${shown.join(", ")}, …` : shown.join(", ");
}
