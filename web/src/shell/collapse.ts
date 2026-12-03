// 左栏各栏的折叠状态：存在 localStorage，刷新页面不丢（PLAN §4.8）。
//
// 「在岗」与「员工」两栏、以及每栏里的分组共用这一套：一个 key 一个 `Set`，
// 里面放被折叠项的标识（实例树用 `n:<address>` / `g:<parent>`，整栏用 `sec`）。

import { useCallback, useState } from "react";

/** 整个左栏的折叠状态（localStorage，刷新不丢）。存 `"1"` 表示折叠；骨架屏（`Skeleton.tsx`）照它画。 */
export const ASIDE_KEY = "crew-aside-collapsed";

export function storedAsideOpen(): boolean {
  try {
    return localStorage.getItem(ASIDE_KEY) !== "1";
  } catch {
    return true;
  }
}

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

/**
 * 返回 [已折叠的标识集合, 切换某一项, 展开一批]。
 *
 * 展开一批是给「左栏跟随焦点」用的（用户 2026-12-02）：聚焦的终端藏在一个折叠着的组里时，
 * 那一行根本不在 DOM 里，得先把父项展开才圈得到、滚得到。
 */
export function useCollapsed(
  key: string,
): [Set<string>, (entry: string) => void, (entries: readonly string[]) => void] {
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
  const expand = useCallback(
    (entries: readonly string[]) => {
      setCollapsed((current) => {
        const next = new Set(current);
        let changed = false;
        for (const entry of entries) {
          if (!next.delete(entry)) continue;
          changed = true;
        }
        if (!changed) return current;
        saveCollapsed(key, next);
        return next;
      });
    },
    [key],
  );
  return [collapsed, toggle, expand];
}
