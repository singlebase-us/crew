// 推理强度（profile.toml 的 `effort`）在表单里的取值。
//
// 五档对 pi / claude / codex 都放开，表单不按 agent 过滤：某个模型不支持某一档，由 agent
// 自己报错（后端核对后的契约，2026-11-30）。

import type { Effort } from "../api/types";

/** 全部档位，从低到高（下拉框的顺序）。 */
export const EFFORTS: readonly Effort[] = ["low", "medium", "high", "xhigh", "max"];

/** 下拉框 `<select>` 的值转回推理强度：空串（「默认」）和认不出的值都是 `null`。 */
export function effortFromSelect(value: string): Effort | null {
  return (EFFORTS as readonly string[]).includes(value) ? (value as Effort) : null;
}

/** 推理强度转成下拉框的值：`null`（默认）用空串表示。 */
export function effortToSelect(effort: Effort | null): string {
  return effort ?? "";
}
