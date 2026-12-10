// 状态图标：左栏的实例行、面板标题栏、协作图的节点与图例都用同一个状态（工作中 / 空闲 / 卡住 /
// 完成 / 未知 / 启动中），以前各画各的 Unicode 字符（● ◐ ▲ ✓ ·）。它们要跟着主题色变（`.st.w` 等只改
// `currentColor`），又要在三处长得一样，所以做成一份组件。
//
// 放在 `widgets/`：`shell/`（实例行）、`workspace/view/`（标题栏）、`flow/`（协作图）都许 import 它
// （PLAN §4.26）。`workspace/registry.ts` 只许 import `workspace/model/`，所以那边的
// `PaneStatus` 名字联合类型是同一份东西的副本，改这里要一起改。

import {
  Circle,
  CircleDashed,
  CircleQuestionMark,
  Ellipsis,
  Triangle,
  type LucideIcon,
} from "lucide-react";

export type StatusName = "working" | "idle" | "blocked" | "done" | "unknown" | "starting" | "waiting";

// working 是实心圆 + 一圈向外扩散的光环（用户 2026-12-08「不要转圈了，改成心跳式」）；光环由 app.css 的
// `::after` 画，只动 transform 与 opacity。
// waiting（自己空闲 / 完成、下级在工作，用户 2026-12-10：左栏、面板标题栏、协作图三处同一个）是同一个实心圆、
// 同一份蓝色，只是不动（用户 2026-12-10「不要用沙漏，直接用蓝点」）：在等的不是在干活，脉动会把它读成
// working。光环被关掉的地方（图例、节点胶囊、减少动态）光环停成静止的一圈，所以「点 + 圈」与「光点」在那里
// 也分得开。
// done / blocked 直接用 lucide 的实心圆与实心三角（用户 2026-12-08「完成不要对勾、卡住不要感叹号」），
// 描边与填充都取 currentColor。
// starting（hc 还没认出刚启动的实例，PLAN §4.8）用「…」：还没开口，和 idle 的断口圆环、unknown 的问号、
// done / waiting 的实心圆点、blocked 的三角都不同形，也不动——动画会让人以为它也是 working，reduced-motion 下还得
// 另写一套。
const ICONS: Record<Exclude<StatusName, "working">, LucideIcon> = {
  idle: CircleDashed,
  blocked: Triangle,
  done: Circle,
  unknown: CircleQuestionMark,
  starting: Ellipsis,
  waiting: Circle,
};

// 12px 下 2.5 比默认的 2 明显粗一档，又不会把断口圆环（idle）的缺口糊死（3 在三倍截图里已经偏肿）。
const LINE_STROKE = 2.5;
// 实心图形描 1.5 让边缘不锯齿；再粗会让圆盘外径超过线框图标。
const SOLID_STROKE = 1.5;

/** 大小默认 12px，和原来当字形用时的 `--mono` 12px 对齐；working 的光环跟着 svg 的实际尺寸走。 */
export function StatusGlyph({ name, size = 12 }: { name: StatusName; size?: number }) {
  if (name === "working") {
    return (
      <span className="st-working" aria-hidden="true">
        <Circle size={size} fill="currentColor" strokeWidth={SOLID_STROKE} />
      </span>
    );
  }
  const Icon = ICONS[name];
  const solid = name === "done" || name === "blocked" || name === "waiting";
  return (
    <Icon
      // 实测 12px 下实心圆的 bbox 是 10.75×10.75，三角形只有 10.75×9.75；加 1px 让两者等高。
      size={name === "blocked" ? size + 1 : size}
      aria-hidden="true"
      strokeWidth={solid ? SOLID_STROKE : LINE_STROKE}
      fill={solid ? "currentColor" : "none"}
    />
  );
}
