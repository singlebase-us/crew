// 终端设置的共享状态：设置页改、终端页读，同一个页面里改完立刻生效（PLAN §4.23）。
// 存 cookie（理由见 `settings.ts` 开头）；别的标签页刷新后才看到新值。

import { useCallback, useSyncExternalStore } from "react";
import { readCookie } from "../i18n/core";
import { parseSettings, serializeSettings, TERM_COOKIE, type TermSettings } from "./settings";

let current: TermSettings | null = null;
const listeners = new Set<() => void>();

function snapshot(): TermSettings {
  if (current === null) current = parseSettings(readCookie(document.cookie, TERM_COOKIE));
  return current;
}

function subscribe(listener: () => void): () => void {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

function store(next: TermSettings): void {
  if (next === current) return;
  current = next;
  document.cookie = `${TERM_COOKIE}=${serializeSettings(next)}; Path=/; SameSite=Strict; Max-Age=31536000`;
  for (const listener of listeners) listener();
}

/** [当前设置, 更新]；更新传一个函数，拿上一份设置算下一份（热键连按时不会丢步）。 */
export function useTermSettings(): [TermSettings, (update: (previous: TermSettings) => TermSettings) => void] {
  const settings = useSyncExternalStore(subscribe, snapshot);
  const update = useCallback((change: (previous: TermSettings) => TermSettings) => store(change(snapshot())), []);
  return [settings, update];
}
