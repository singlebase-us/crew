// 协作图的「铺满页面」（PLAN §4.16）：只用 CSS 把 `#flow` 固定在视口上，盖住顶栏和左栏。
//
// 不走 Fullscreen API（用户 2026-11-26：只要在页面内铺满，不要整块屏幕全屏），所以没有
// `fullscreenchange`，也没有第二种状态：开 / 关而已。浏览器在页面内铺满时不管 Esc：Esc 由全应用唯一
// 的按键分发（`keys/`）算成 `escape` 命令，经工作区交给协作图面板（`panes/flow.tsx`）调
// `exitFullscreen`。状态放在模块里而不是组件里，就是为了让面板不经组件也能退出。

import { useCallback, useEffect, useSyncExternalStore } from "react";

export interface Fullscreen {
  on: boolean;
  toggle: () => void;
}

let on = false;
const listeners = new Set<() => void>();

function set(next: boolean): void {
  if (next === on) return;
  on = next;
  for (const listener of listeners) listener();
}

function subscribe(listener: () => void): () => void {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

/** 退出铺满；本来就没铺满时返回 `false`（Esc 留给别人）。 */
export function exitFullscreen(): boolean {
  if (!on) return false;
  set(false);
  return true;
}

/** 只读：此刻是否铺满（铺满时盖住了同一页的终端，「在看」不算它们，PLAN §4.26）。不像 `useFullscreen` 那样卸载即复位。 */
export function useFullscreenOn(): boolean {
  return useSyncExternalStore(subscribe, () => on);
}

export function useFullscreen(): Fullscreen {
  const value = useSyncExternalStore(subscribe, () => on);
  // 离开协作图就不再铺满：下次进来是普通视图（改之前状态在组件里，卸载即复位）。
  useEffect(() => () => set(false), []);
  const toggle = useCallback(() => set(!on), []);
  return { on: value, toggle };
}
