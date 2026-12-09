// 本页刚写出去、轮询还没带回来的已读轮次（地址 → turn，PLAN §4.26「在看与已读」）。放在模块里，左栏、
// 面板标题栏、协作图都从这一份读，显示立刻变「空闲」，不等下一次轮询（同 herdr-app 的 `written_seen`）。
// 只有 `shell/useSeen.ts` 写它。

import { useSyncExternalStore } from "react";

let written: ReadonlyMap<string, number> = new Map();
const listeners = new Set<() => void>();

export function seenWritten(): ReadonlyMap<string, number> {
  return written;
}

export function setSeenWritten(next: ReadonlyMap<string, number>): void {
  if (next === written) return;
  written = next;
  for (const listener of listeners) listener();
}

function subscribe(listener: () => void): () => void {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

export function useSeenWritten(): ReadonlyMap<string, number> {
  return useSyncExternalStore(subscribe, seenWritten);
}
