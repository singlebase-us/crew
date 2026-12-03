// 主题：默认跟随系统，按钮在亮 / 暗之间切换并记住（PLAN §4.6）。
// 变量都在 app.css 的 `:root` 与 `:root[data-theme="light"]` 里。
//
// 没有存过选择时**不写** `data-theme`：app.css 里亮色同时挂在
// `:root[data-theme="light"]` 与 `@media (prefers-color-scheme: light) :root:not([data-theme="dark"])`
// 下，不写就等于交给系统；写死一个值会让「跟随系统」在用户切换系统主题后失效。

import { useCallback, useEffect, useState } from "react";

export type Theme = "light" | "dark";

const THEME_KEY = "crew-theme";

const LIGHT_QUERY = "(prefers-color-scheme: light)";

export function systemTheme(): Theme {
  return window.matchMedia(LIGHT_QUERY).matches ? "light" : "dark";
}

function storedTheme(): Theme | null {
  try {
    const value = localStorage.getItem(THEME_KEY);
    return value === "light" || value === "dark" ? value : null;
  } catch {
    // 隐私模式：存不了就只跟系统。
    return null;
  }
}

function applyTheme(theme: Theme | null): void {
  if (theme === null) delete document.documentElement.dataset["theme"];
  else document.documentElement.dataset["theme"] = theme;
}

/**
 * 首帧之前套上存下的主题（main.tsx 在挂 React 之前调）：等 effect 再套的话，用户选的和系统不同时，
 * 第一帧按系统配色画，紧接着换色，桌面 app 启动时就是一闪（用户 2026-12-03）。
 */
export function applyStoredTheme(): void {
  applyTheme(storedTheme());
}

/** 存下选择并生效（`null` = 回到跟随系统）。 */
function remember(theme: Theme | null, setChosen: (theme: Theme | null) => void): void {
  try {
    if (theme === null) localStorage.removeItem(THEME_KEY);
    else localStorage.setItem(THEME_KEY, theme);
  } catch {
    // 隐私模式：存不了就只管这一次。
  }
  setChosen(theme);
}

/**
 * 返回 [当前生效的主题, 指定主题]；当前生效的主题 = 用户选过的，否则跟系统。
 * 只有设置页用第二个直接选浅色 / 深色（顶栏的切换按钮已删，用户 2026-11-29）。
 */
export function useTheme(): [Theme, (theme: Theme) => void] {
  const [chosen, setChosen] = useState<Theme | null>(storedTheme);
  const [system, setSystem] = useState<Theme>(systemTheme);

  useEffect(() => {
    const query = window.matchMedia(LIGHT_QUERY);
    const onChange = (event: MediaQueryListEvent) => setSystem(event.matches ? "light" : "dark");
    query.addEventListener("change", onChange);
    return () => query.removeEventListener("change", onChange);
  }, []);

  const theme = chosen ?? system;

  useEffect(() => {
    applyTheme(chosen);
  }, [chosen]);

  const choose = useCallback((next: Theme) => remember(next, setChosen), []);

  return [theme, choose];
}
