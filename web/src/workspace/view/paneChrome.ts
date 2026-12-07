// 分屏面板的标题栏与拖动条（PLAN §4.26）：能算的都算在这里，组件只管画、只管转发。
// 这里不认识终端、shell、页面：标题要显示什么由内容算好（`workspace/registry.ts` 的 `PaneTitle`）。

import type { Msg } from "../../i18n/core";

/**
 * 关闭按钮的两种样子（PLAN §4.26「两种面板」）：由内容给的 `closes` 决定，视图只画。
 * `detach` 只断开查看（×，终端继续跑）；`end` 连终端一起结束（电源，网页新开的 shell）。
 */
/** 按钮上的图标（lucide 的 `X` / `Power`，由视图画）。 */
export type CloseIcon = "x" | "power";

export interface CloseAffordance {
  icon: CloseIcon;
  /** 悬浮提示与无障碍名字。 */
  label: Msg;
}

export function closeAffordance(closes: "detach" | "end"): CloseAffordance {
  return closes === "end"
    ? { icon: "power", label: "Close and end this shell" }
    : { icon: "x", label: "Close (the terminal keeps running)" };
}

/** 分屏方向：`r` 左右分（拖动条是竖的，改宽度），`c` 上下分（拖动条是横的，改高度）。 */
export type SplitDirection = "r" | "c";

/** 方向键一步、按住 Shift 一步；Home / End 到两头，Enter 回一半（PLAN §4.26）。 */
const STEP = 0.05;
const BIG_STEP = 0.2;
const MIN_RATIO = 0.1;
const MAX_RATIO = 0.9;
const HALF = 0.5;

/**
 * 拖动条上按这些键以后的比例；别的键返回 `null`（交给别人）。
 *
 * 返回的是**没夹**的原值：一格至少 20 列 × 5 行，那要看容器像素，只有 `workspace/model` 的 `setRatio`
 * 知道（PLAN §4.26「比例夹紧在模型里」）。这里再夹一次就会和模型打架。
 */
export function dividerRatio(
  direction: SplitDirection,
  key: string,
  shift: boolean,
  ratio: number,
): number | null {
  const step = shift ? BIG_STEP : STEP;
  const grow = direction === "r" ? "ArrowRight" : "ArrowDown";
  const shrink = direction === "r" ? "ArrowLeft" : "ArrowUp";
  if (key === grow) return ratio + step;
  if (key === shrink) return ratio - step;
  if (key === "Home") return MIN_RATIO;
  if (key === "End") return MAX_RATIO;
  if (key === "Enter") return HALF;
  return null;
}

/**
 * 拖动了 `delta` 像素以后的比例：`start` 是按下时的比例，`extent` 是整个分屏在这条方向上的像素长度
 * （容器还没排版好、量为 0 时原样返回，免得除零把比例打成 `Infinity`）。
 */
export function dragRatio(start: number, delta: number, extent: number): number {
  return extent <= 0 ? start : start + delta / extent;
}

/** `aria-valuenow`：比例按百分比取整（`aria-valuemin` / `aria-valuemax` 是 10 / 90）。 */
export function percent(ratio: number): number {
  return Math.round(ratio * 100);
}
