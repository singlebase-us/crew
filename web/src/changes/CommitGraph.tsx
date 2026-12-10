// 提交图的一格（侧栏「历史」每行左边那一块）：按 `graph.ts` 算好的泳道画线和点。
//
// 用 `<canvas>` 画而不是手写 `<svg>`：`web/src/arch.test.ts` 不许在名单之外手写 `<svg>`（名单只许删不许加，
// 加要先改 PLAN §4.14 与 AGENTS.md），canvas 也不受 CSP 的 `img-src` / `style-src` 限制。每行一块，行高固定，
// 上下边沿的线在相邻两行接上，所以不用一整张大图、也不用知道每行的位置（虚拟滚动以后也接得上）。
// 颜色是终端主题的 ANSI 色（`graph.ts::lanePalette`，用户在设置里选的终端主题 / 深浅色），每次渲染都重画，主题
// 一换就跟上；线和点只是装饰，读屏读的是那一行的按钮文字。

import { type CSSProperties, useLayoutEffect, useRef } from "react";
import type { GraphRow } from "./graph";

/** 一条泳道多宽、行多高（px）；行高与 `.chg-row` 一致。 */
export const LANE_PX = 12;
export const ROW_PX = 26;
/** 画布最多画这么多条泳道，再多的在右边截掉（侧栏 260 px 起，再宽字就没地方了）。 */
export const MAX_LANES = 8;

/** 没拿到终端配色时（还没读到设置）退回界面主题的几种状态色。 */
const FALLBACK = ["--w", "--d", "--accent", "--i"];

export function CommitGraphCell({ row, width, merge, colors }: { row: GraphRow; width: number; merge: boolean; colors: readonly string[] }) {
  const canvas = useRef<HTMLCanvasElement | null>(null);
  const lanes = Math.min(Math.max(width, 1), MAX_LANES);
  const cssWidth = lanes * LANE_PX + 4;
  useLayoutEffect(() => {
    const el = canvas.current;
    const ctx = el?.getContext("2d");
    if (el === null || el === undefined || ctx === null || ctx === undefined) return;
    const ratio = window.devicePixelRatio || 1;
    el.width = Math.round(cssWidth * ratio);
    el.height = Math.round(ROW_PX * ratio);
    ctx.setTransform(ratio, 0, 0, ratio, 0, 0);
    ctx.clearRect(0, 0, cssWidth, ROW_PX);
    const styles = getComputedStyle(el);
    // 泳道颜色取终端主题的 ANSI 色（`lanePalette`，`App` 传进来）；按泳道号轮用。
    const color = (lane: number) =>
      colors.length > 0 ? (colors[lane % colors.length] ?? "#888") : styles.getPropertyValue(FALLBACK[lane % FALLBACK.length] ?? "--w").trim() || "#888";
    const x = (lane: number) => 2 + LANE_PX / 2 + lane * LANE_PX;
    const mid = ROW_PX / 2;
    ctx.lineWidth = 1.5;
    ctx.lineCap = "round";
    const line = (lane: number, from: [number, number], to: [number, number]) => {
      if (lane >= MAX_LANES && from[0] >= x(MAX_LANES)) return;
      ctx.strokeStyle = color(lane);
      ctx.beginPath();
      ctx.moveTo(from[0], from[1]);
      if (from[0] === to[0]) ctx.lineTo(to[0], to[1]);
      else ctx.bezierCurveTo(from[0], (from[1] + to[1]) / 2, to[0], (from[1] + to[1]) / 2, to[0], to[1]);
      ctx.stroke();
    };
    for (const lane of row.through) line(lane, [x(lane), 0], [x(lane), ROW_PX]);
    for (const lane of row.into) line(lane, [x(lane), 0], [x(row.lane), mid]);
    for (const lane of row.out) line(lane, [x(row.lane), mid], [x(lane), ROW_PX]);
    // 点：普通提交实心，合并提交空心圈（同 VS Code Git Graph）。
    ctx.beginPath();
    ctx.arc(x(row.lane), mid, merge ? 3.5 : 3.25, 0, Math.PI * 2);
    if (merge) {
      ctx.fillStyle = styles.getPropertyValue("--panel").trim() || "#111";
      ctx.fill();
      ctx.strokeStyle = color(row.lane);
      ctx.lineWidth = 2;
      ctx.stroke();
    } else {
      ctx.fillStyle = color(row.lane);
      ctx.fill();
    }
  });
  // 显示尺寸经 CSS 变量给（React 的 style 走 CSSOM，严格 CSP 下可用）；画布像素按 devicePixelRatio 放大，不糊。
  return <canvas ref={canvas} className="chg-graph" style={{ "--graph-w": `${cssWidth}px` } as CSSProperties} aria-hidden="true" />;
}
