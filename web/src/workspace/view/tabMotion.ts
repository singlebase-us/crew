// 标签栏的位置动画（用户 2026-12-09「顶部的 tab 要改成像 obsidian 那样内嵌进去的，且 smooth」，PLAN §4.26）。
//
// 底色、文字、反向圆角、悬停底的淡入淡出是 CSS 过渡（`app.css` 的 `.sheet-tab`）；这里管 CSS 过渡做不到的：
// 标签的位置。新开、关闭、拖动 / 右键 / `Alt+←/→` 换位置、改名换宽度之后，React 一次就把 DOM 摆到新位置，
// 这里用 FLIP（First–Last–Invert–Play）把每个挪了位置的标签从旧位置滑过去：每次提交后记下各标签的
// `offsetLeft`（相对标签条，和滚动无关），下次提交比一比，挪了的就用 Web Animations 从差值补间到 0。
// 新出现的标签从下面浮上来淡入；标签条本身的宽度也补间，滚动区外的「+」跟着它的右沿走，不跳。
//
// 不写 `style` 属性（CSP 没有 `unsafe-inline`）：`Element.animate` 只加动画效果，结束后什么都不留。
// `prefers-reduced-motion: reduce` 时一个动画都不起，直接到位。

import { type RefObject, useLayoutEffect, useRef } from "react";

/** 一次提交后的标签条：每个标签页的左边位置（按 sheet id）、标签条自身的宽度、内容总宽（`scrollWidth`）。 */
export interface StripSnapshot {
  tabs: ReadonlyMap<string, number>;
  width: number;
  content: number;
}

export interface TabMotionPlan {
  /** 位置变了的标签：要从 `dx` 处（相对新位置）滑回 0。 */
  slides: Array<{ id: string; dx: number }>;
  /** 新出现的标签（第一次记录时不算：页面刚打开不该所有标签一起浮上来）。 */
  enters: string[];
  /** 标签条宽度从多少补间到多少；没变是 `null`。 */
  strip: { from: number; to: number } | null;
}

/** 小于半个像素的差当作没动（亚像素取整的噪声）。 */
const EPSILON = 0.5;

/**
 * 比较前后两次提交，算出要起哪些动画。`before` 为 `null` 是第一次记录：什么都不动；上次一个标签都没有（页面刚挂上、
 * 工作区还没恢复）同样不动，不然恢复出来的整排标签会从空标签条里一起长出来。
 */
export function planTabMotion(before: StripSnapshot | null, after: StripSnapshot): TabMotionPlan {
  if (before === null || before.tabs.size === 0) return { slides: [], enters: [], strip: null };
  const slides: Array<{ id: string; dx: number }> = [];
  const enters: string[] = [];
  for (const [id, left] of after.tabs) {
    const old = before.tabs.get(id);
    if (old === undefined) enters.push(id);
    else if (Math.abs(old - left) >= EPSILON) slides.push({ id, dx: old - left });
  }
  // 标签条宽度只在标签本身变了（增删、挪位、改名换宽）时补间；拖左栏、缩窗口改的宽度直接到位，不拖泥带水。
  const changed =
    slides.length > 0 ||
    enters.length > 0 ||
    Math.abs(before.content - after.content) >= EPSILON ||
    [...before.tabs.keys()].some((id) => !after.tabs.has(id));
  const strip = changed && Math.abs(before.width - after.width) >= EPSILON ? { from: before.width, to: after.width } : null;
  return { slides, enters, strip };
}

/**
 * 标签条宽度的补间正在跑（`inFlight` 是它的起止）时，这次提交量出的自然宽度还是它的终点：原样接着跑，不从头再来
 * （新开一页后，溢出判断、提示等引起的重渲染都会走到这里；从头再来就是缓动曲线重置、看着一顿）。
 */
export function continuesStrip(inFlight: { from: number; to: number } | null, natural: number): boolean {
  return inFlight !== null && Math.abs(inFlight.to - natural) < EPSILON;
}

/** `getComputedStyle(...).transform` 里的横向位移（`matrix(a, b, c, d, tx, ty)`）；没有就是 0。 */
export function translateXOf(transform: string): number {
  const match = /^matrix\(([^)]*)\)$/.exec(transform.trim());
  if (match === null) return 0;
  const parts = match[1]?.split(",") ?? [];
  const tx = Number(parts[4]);
  return Number.isFinite(tx) ? tx : 0;
}

const SLIDE = { duration: 180, easing: "cubic-bezier(0.2, 0.8, 0.2, 1)" } as const;
const ENTER = { duration: 160, easing: "ease-out" } as const;
const SLIDE_ID = "tab-slide";
const STRIP_ID = "tab-strip";
/** 实例与员工数据到了之后多等这么久才开始做位置动画（开页时的对账见 `useTabMotion`）。 */
const SETTLE_MS = 800;

/** 系统是否要求减少动态效果（标签栏的位置动画、平滑滚动都看它）。 */
export function prefersReducedMotion(): boolean {
  return typeof window.matchMedia === "function" && window.matchMedia("(prefers-reduced-motion: reduce)").matches;
}

function running(el: Element, id: string): Animation[] {
  return typeof el.getAnimations === "function" ? el.getAnimations().filter((animation) => animation.id === id) : [];
}

/**
 * 标签条宽度的补间结束后再做 `fn`（量溢出、把当前标签滚进视野）：补间中 `clientWidth` 还是半路的宽度，
 * 按它判断会把没溢出的标签条当成溢出（两端闪一下渐隐、还去滚一下）。补间被接续或换成新的一条时跟着等新的那条。
 * 同一个 `fn` 只排一次。
 */
const settling = new WeakMap<Element, Set<() => void>>();
export function whenStripSettles(el: HTMLElement, fn: () => void): void {
  const current = running(el, STRIP_ID)[0];
  if (current === undefined) {
    fn();
    return;
  }
  const queued = settling.get(el) ?? new Set<() => void>();
  if (queued.has(fn)) return;
  queued.add(fn);
  settling.set(el, queued);
  const retry = () => {
    queued.delete(fn);
    if (el.isConnected) whenStripSettles(el, fn);
  };
  current.finished.then(retry, retry);
}

/**
 * 每次提交后比一比标签位置并起动画。`strip` 是 `.sheet-tabs`（要 `position: relative`，标签的 `offsetLeft`
 * 才相对它），标签是它下面带 `data-sheet` 的直接子元素。`enabled` 为否时只记位置不动画：页面刚打开、实例与员工
 * 数据还没到时，名字和图标会从地址换成正式的叫法，宽度跟着变，那不是用户的操作，不该让整排标签滑一遍。
 * `key` 概括「会改标签位置或宽度的内容」：和上次相同的提交只记位置、不起新动画（在跑的照旧接着跑）。
 * 数据到了之后还有一小段对账（恢复的布局里已经不在的终端被摘掉、名字换成正式叫法），`SETTLE_MS` 内同样只记位置。
 */
export function useTabMotion(strip: RefObject<HTMLDivElement | null>, enabled: boolean, key: string): void {
  const last = useRef<StripSnapshot | null>(null);
  const lastKey = useRef<string | null>(null);
  const enabledAt = useRef<number | null>(null);
  const stripRun = useRef<{ from: number; to: number } | null>(null);
  // 不带依赖：每次提交都要比（顺序、数量、名字、重命名输入框都会挪位置），没变时只是几次读布局。
  useLayoutEffect(() => {
    const el = strip.current;
    if (el === null) return;
    const items = Array.from(el.querySelectorAll<HTMLElement>(":scope > [data-sheet]"));
    // 标签的 `offsetLeft` 不受 transform 影响，正在滑的标签也能直接读到布局位置，不用先停掉它的动画。
    const tabs = new Map(items.map((item) => [item.dataset.sheet ?? "", item.offsetLeft]));
    // 标签条的自然宽度要把宽度补间拿掉才量得到：先摘下它的效果（同一个 Animation 对象、时间轴不动），量完终点没变
    // 就原样挂回去接着跑，变了才取消。
    const stripAnim = running(el, STRIP_ID)[0];
    const shownWidth = el.getBoundingClientRect().width;
    const inFlight = stripAnim === undefined ? null : stripRun.current;
    const effect = stripAnim?.effect ?? null;
    if (stripAnim !== undefined) stripAnim.effect = null;
    const after: StripSnapshot = { tabs, width: el.getBoundingClientRect().width, content: el.scrollWidth };
    const before = last.current;
    last.current = after;
    const keyChanged = lastKey.current !== key;
    lastKey.current = key;
    if (!enabled) enabledAt.current = null;
    else enabledAt.current ??= performance.now();
    const settled = enabledAt.current !== null && performance.now() - enabledAt.current >= SETTLE_MS;
    const animate = before !== null && settled && !prefersReducedMotion();
    if (stripAnim !== undefined) {
      if (animate && continuesStrip(inFlight, after.width)) stripAnim.effect = effect;
      else stripAnim.cancel();
    }
    if (!animate) {
      stripRun.current = null;
      return;
    }
    if (!keyChanged) {
      if (inFlight !== null && !continuesStrip(inFlight, after.width)) stripRun.current = null;
      return;
    }
    const plan = planTabMotion({ ...before, width: stripAnim === undefined ? before.width : shownWidth }, after);
    for (const { id, dx } of plan.slides) {
      const item = items.find((entry) => entry.dataset.sheet === id);
      if (item === undefined) continue;
      // 半路又挪了：从画面上的位置（布局 + 当前位移）接着滑，不回跳。
      const sliding = running(item, SLIDE_ID);
      const shown = sliding.length > 0 ? translateXOf(getComputedStyle(item).transform) : 0;
      for (const animation of sliding) animation.cancel();
      item.animate([{ transform: `translateX(${dx + shown}px)` }, { transform: "translateX(0)" }], { ...SLIDE, id: SLIDE_ID });
    }
    for (const id of plan.enters) {
      const item = items.find((entry) => entry.dataset.sheet === id);
      item?.animate(
        [
          { opacity: 0, transform: "translateY(6px)" },
          { opacity: 1, transform: "translateY(0)" },
        ],
        ENTER,
      );
    }
    if (plan.strip !== null && !continuesStrip(inFlight, after.width)) {
      el.animate([{ width: `${plan.strip.from}px` }, { width: `${plan.strip.to}px` }], { ...SLIDE, id: STRIP_ID });
      stripRun.current = plan.strip;
    } else if (plan.strip === null && inFlight !== null && !continuesStrip(inFlight, after.width)) {
      stripRun.current = null;
    }
  });
}
