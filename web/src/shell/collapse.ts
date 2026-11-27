// 左栏各栏的折叠状态：存在 localStorage，刷新页面不丢（PLAN §4.8）。
//
// 「在岗」与「员工」两栏、以及每栏里的分组共用这一套：一个 key 一个 `Set`，
// 里面放被折叠项的标识（实例树用 `n:<address>` / `g:<parent>`，整栏用 `sec`）。

import { useCallback, useState } from "react";

export function loadCollapsed(key: string): Set<string> {
  try {
    const raw = localStorage.getItem(key);
    const parsed: unknown = raw ? JSON.parse(raw) : [];
    return new Set(
      Array.isArray(parsed) ? parsed.filter((item): item is string => typeof item === "string") : [],
    );
  } catch {
    return new Set();
  }
}

export function saveCollapsed(key: string, collapsed: Set<string>): void {
  try {
    localStorage.setItem(key, JSON.stringify([...collapsed]));
  } catch {
    // 隐私模式：折叠状态不记住，不影响功能。
  }
}

/** 返回 [已折叠的标识集合, 切换某一项]。 */
export function useCollapsed(key: string): [Set<string>, (entry: string) => void] {
  const [collapsed, setCollapsed] = useState<Set<string>>(() => loadCollapsed(key));
  const toggle = useCallback(
    (entry: string) => {
      setCollapsed((current) => {
        const next = new Set(current);
        if (next.has(entry)) next.delete(entry);
        else next.add(entry);
        saveCollapsed(key, next);
        return next;
      });
    },
    [key],
  );
  return [collapsed, toggle];
}
