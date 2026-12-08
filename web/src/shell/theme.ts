// 界面明暗（PLAN §4.36.2 `ui.theme`）：设置里选的是「跟随系统 / 深色 / 浅色」三选一，存 app.toml；
// 生效的明暗写到 `<html data-theme>`，「跟随系统」不写，交给 `@media (prefers-color-scheme: light)`
// （`app.css` 的 `:root:not([data-theme="dark"])`）。外壳那边拿生效的明暗画窗口底色（`set_ui_theme`）。

import { useCallback, useEffect, useSyncExternalStore } from "react";
import type { SettingsValues } from "../prefs/appToml";
import { appConfigStore } from "../prefs/store";

/** 生效的明暗（画界面、挑终端配色、告诉外壳）。 */
export type Theme = "light" | "dark";
/** 设置里选的值：`system` 就是「跟随系统」。 */
export type ThemeChoice = Theme | "system";

const LIGHT_QUERY = "(prefers-color-scheme: light)";

/** 系统现在的明暗。 */
export function systemTheme(): Theme {
  return window.matchMedia(LIGHT_QUERY).matches ? "light" : "dark";
}

/** 选中的值 → 现在生效的明暗；「跟随系统」问系统。 */
export function effectiveTheme(choice: ThemeChoice): Theme {
  return choice === "system" ? systemTheme() : choice;
}

/** 生效的明暗落到 `<html data-theme>`：`system` 不写，让 `app.css` 的媒体查询接手。 */
export function applyTheme(choice: ThemeChoice): void {
  const root = document.documentElement;
  if (choice === "system") delete root.dataset["theme"];
  else root.dataset["theme"] = choice;
}

export function themeChoiceOf(values: SettingsValues): ThemeChoice {
  return values["ui.theme"];
}

function subscribeSystem(listener: () => void): () => void {
  const query = window.matchMedia(LIGHT_QUERY);
  query.addEventListener("change", listener);
  return () => query.removeEventListener("change", listener);
}

/** 设置里选的那个值 + 改它的回调（设置页的三个 radio）。 */
export function useThemeChoice(): [ThemeChoice, (choice: ThemeChoice) => void] {
  const store = appConfigStore();
  const choice = useSyncExternalStore(store.subscribe, () => themeChoiceOf(store.state().values));
  const choose = useCallback(
    (next: ThemeChoice) => {
      store.change({ "ui.theme": next });
    },
    [store],
  );
  return [choice, choose];
}

/** 现在生效的明暗：「跟随系统」时跟着系统走（改了会重画）。同时把它写到 `<html data-theme>`。 */
export function useTheme(): Theme {
  const [choice] = useThemeChoice();
  const system = useSyncExternalStore(subscribeSystem, systemTheme);
  const theme = choice === "system" ? system : choice;
  useEffect(() => {
    applyTheme(choice);
  }, [choice]);
  return theme;
}
