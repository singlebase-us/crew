// 状态图标：左栏的实例行、面板标题栏、协作图的节点与图例都用同一个状态（工作中 / 空闲 / 卡住 /
// 完成 / 未知），以前各画各的 Unicode 字符（● ◐ ▲ ✓ ·）。它们要跟着主题色变（`.st.w` 等只改
// `currentColor`），又要在三处长得一样，所以做成一份组件。
//
// 放在 `widgets/`：`shell/`（实例行）、`workspace/view/`（标题栏）、`flow/`（协作图）都许 import 它
// （PLAN §4.26）。`workspace/registry.ts` 只许 import `workspace/model/`，所以那边的
// `PaneStatus` 名字联合类型是同一份东西的副本，改这里要一起改。

import {
  CircleCheck,
  CircleDashed,
  CirclePlay,
  CircleQuestionMark,
  TriangleExclamationPoint,
  type LucideIcon,
} from "lucide-react";

export type StatusName = "working" | "idle" | "blocked" | "done" | "unknown";

const ICONS: Record<StatusName, LucideIcon> = {
  working: CirclePlay,
  idle: CircleDashed,
  blocked: TriangleExclamationPoint,
  done: CircleCheck,
  unknown: CircleQuestionMark,
};

/** 大小默认 12px，和原来当字形用时的 `--mono` 12px 对齐；边框粗细继承 lucide 的 2。 */
export function StatusGlyph({ name, size = 12 }: { name: StatusName; size?: number }) {
  const Icon = ICONS[name];
  return <Icon size={size} aria-hidden="true" />;
}
