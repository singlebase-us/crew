// 全局的秒表（PLAN §4.38.5）：所有走秒的节点共用一个 1 秒定时器，不是每个节点一个。
//
// 有订阅者才起定时器，最后一个退订时清掉；只有正在工作的那块时长订阅，图的布局与其余节点不随之重渲染。
// 数字更新不是动画，`prefers-reduced-motion` 不影响它。

import { useSyncExternalStore } from "react";

const TICK_MS = 1000;

const listeners = new Set<() => void>();
let timer: number | null = null;
let now = Date.now();

function subscribe(listener: () => void): () => void {
  listeners.add(listener);
  if (timer === null) {
    now = Date.now();
    timer = window.setInterval(() => {
      now = Date.now();
      for (const l of listeners) l();
    }, TICK_MS);
  }
  return () => {
    listeners.delete(listener);
    if (listeners.size === 0 && timer !== null) {
      window.clearInterval(timer);
      timer = null;
    }
  };
}

/** 定时器没在跑时（第一个订阅者渲染时）`now` 可能是很久以前的：过期一秒以上才换，连续调用拿到同一个值。 */
function snapshot(): number {
  if (timer === null && Date.now() - now >= TICK_MS) now = Date.now();
  return now;
}

/** 现在（本机的钟，毫秒），每秒更新一次。 */
export function useSecond(): number {
  return useSyncExternalStore(subscribe, snapshot);
}
