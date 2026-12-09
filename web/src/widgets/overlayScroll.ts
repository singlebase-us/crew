// 覆盖式滚动条的几何（`OverlayScrollbar.tsx` 用）：滑块长度与位置、拖动换算、点轨道翻页。
// 纯函数，单独测；组件只负责量尺寸、写 CSS 变量和接指针事件。

/** 滑块最短多长（px）：内容很长时也要点得中、看得见。 */
export const THUMB_MIN = 24;

/** 点轨道一次翻多少：视口高度的这个比例（Chromium 原生滚动条翻页也留一截重叠，读着不丢行）。 */
export const PAGE_FRACTION = 0.875;

/** 滚动 / 拖动停下后细条再停多久才淡出（ms），macOS / VS Code 的覆盖式滚动条差不多这个量级。 */
export const REVEAL_HOLD_MS = 1000;

export interface ScrollBox {
  scrollTop: number;
  scrollHeight: number;
  clientHeight: number;
}

export interface Thumb {
  /** 滑块长度（px）。 */
  size: number;
  /** 滑块离轨道顶端多远（px）。 */
  offset: number;
}

/**
 * 内容放得下（差不到 1px，分数缩放下 scrollHeight 会比 clientHeight 多出零点几）时返回 `null`，
 * 不画滑块；否则按「视口 / 内容」的比例定长度，按滚动比例定位置，都夹在轨道里。
 */
export function thumbOf(box: ScrollBox, track: number): Thumb | null {
  const range = box.scrollHeight - box.clientHeight;
  if (range < 1 || track <= 0 || box.scrollHeight <= 0) return null;
  const size = Math.min(track, Math.max(THUMB_MIN, Math.round((track * box.clientHeight) / box.scrollHeight)));
  const free = track - size;
  const ratio = Math.min(1, Math.max(0, box.scrollTop / range));
  return { size, offset: Math.round(free * ratio) };
}

/** 拖着滑块走了 `dy`（px）后的 scrollTop：滑块可动的那段轨道对应整个可滚范围。 */
export function dragScrollTop(box: ScrollBox, track: number, startTop: number, dy: number): number {
  const range = box.scrollHeight - box.clientHeight;
  const thumb = thumbOf(box, track);
  if (thumb === null || range <= 0) return 0;
  const free = track - thumb.size;
  const top = free > 0 ? startTop + (dy * range) / free : startTop;
  return Math.min(range, Math.max(0, top));
}

/** 点在轨道上（不在滑块上）的 `y`：滑块上方往上翻一页、下方往下翻一页，返回 scrollTop 的增量。 */
export function pageStep(thumb: Thumb, y: number, clientHeight: number): number {
  const page = Math.round(clientHeight * PAGE_FRACTION);
  if (y < thumb.offset) return -page;
  if (y >= thumb.offset + thumb.size) return page;
  return 0;
}

/** 细条的出现状态（用户 2026-12-09：「左侧栏的 scroll bar 要自动隐藏」）。 */
export interface Reveal {
  /** 最近一次滚动让细条出现的时刻（`performance.now()` 的毫秒）；`null` = 挂载后还没滚过。 */
  scrolledAt: number | null;
  /** 指针在左栏里（含细条自己）。 */
  hover: boolean;
  /** 正在拖滑块。 */
  dragging: boolean;
}

/** 还没滚动、指针也不在左栏时的初始状态：细条藏着。 */
export const REVEAL_IDLE: Reveal = { scrolledAt: null, hover: false, dragging: false };

/** 滚了一下（滚轮、触控板、键盘、`scrollIntoView`、拖滑块都会触发容器的 `scroll`）。 */
export function revealOnScroll(state: Reveal, at: number): Reveal {
  return { ...state, scrolledAt: at };
}

export function revealOnHover(state: Reveal, hover: boolean): Reveal {
  return state.hover === hover ? state : { ...state, hover };
}

/** 开始拖滑块时一直显示；松开后按「刚滚过」算，指针还在左栏就靠 `hover` 接着显示。 */
export function revealOnDrag(state: Reveal, dragging: boolean, at: number): Reveal {
  return dragging ? { ...state, dragging } : { ...state, dragging, scrolledAt: at };
}

/** 此刻该不该显示细条：拖动中、指针在左栏里，或刚滚过不到 `REVEAL_HOLD_MS`。 */
export function revealShown(state: Reveal, now: number, hold = REVEAL_HOLD_MS): boolean {
  if (state.dragging || state.hover) return true;
  return state.scrolledAt !== null && now - state.scrolledAt < hold;
}

/**
 * 还要多久该重新判一次（ms）；`null` = 现在不用排计时（已经藏着，或被悬停 / 拖动钉住）。
 * 组件用它排一次 `setTimeout`，不在滚动时每帧算。
 */
export function revealHideDelay(state: Reveal, now: number, hold = REVEAL_HOLD_MS): number | null {
  if (!revealShown(state, now, hold)) return null;
  if (state.dragging || state.hover) return null;
  return Math.max(0, Math.min(hold, hold - (now - (state.scrolledAt ?? 0))));
}
