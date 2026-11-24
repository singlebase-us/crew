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

/** 返回 [当前生效的主题, 切换]；当前生效的主题 = 用户选过的，否则跟系统。 */
export function useTheme(): [Theme, () => void] {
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

  const toggle = useCallback(() => {
    const next: Theme = theme === "light" ? "dark" : "light";
    try {
      localStorage.setItem(THEME_KEY, next);
    } catch {
      // 同上，不影响本次切换。
    }
    setChosen(next);
  }, [theme]);

  return [theme, toggle];
}
