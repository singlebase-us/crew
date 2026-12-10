// 界面主题（PLAN §4.36.2 `ui.theme`，ADR 0009 §3.11）：设置里选的是「跟随系统 / 深色 / 浅色」三选一，存 app.toml。
// 生效的主题由 `watchTheme` 算出并写进页面：它是唯一调 `theme/apply` 与外壳 `set_ui_theme` 的地方，由 `main.tsx`
// 在挂 React 之前启动，在模块级跑、不依赖 React 树，所以 serve 没连上（骨架屏）时系统切明暗、手改 app.toml 也照样生效。
// 组件只读结果（`useTheme`）。

import { useCallback, useSyncExternalStore } from "react";
import type { SettingsValues } from "../prefs/appToml.ts";
import { appConfigStore, type ConfigStore } from "../prefs/store.ts";
import { applyTheme, type RequestFrame, type ThemeRoot } from "../theme/apply.ts";
import { type Appearance, CREW, type ResolvedTheme, resolveTheme, sameTheme } from "../theme/resolve.ts";

/** 生效的明暗（挑终端配色、告诉外壳）。 */
export type Theme = Appearance;
/** 设置里选的值：`system` 就是「跟随系统」。 */
export type ThemeChoice = Theme | "system";

const LIGHT_QUERY = "(prefers-color-scheme: light)";

/** 系统现在的明暗：只有明确是浅色才算浅色（同改之前 `@media (prefers-color-scheme: light)` 的判断）。 */
export function systemTheme(): Theme {
  return window.matchMedia(LIGHT_QUERY).matches ? "light" : "dark";
}

export function themeChoiceOf(values: SettingsValues): ThemeChoice {
  return values["ui.theme"];
}

/** `watchTheme` 用到的外部东西；`main.tsx` 只传外壳的 `set_ui_theme`，其余取页面上的，测试里全换成替身。 */
export interface ThemeWatchDeps {
  /** 外壳据此画窗口底色、记下来给下次启动的首帧（`api/desktop.ts` 的 `setUiTheme`）。 */
  setUiTheme: (appearance: Appearance) => void;
  config?: Pick<ConfigStore, "state" | "subscribe">;
  /** `matchMedia("(prefers-color-scheme: light)")`。 */
  media?: Pick<MediaQueryList, "matches" | "addEventListener" | "removeEventListener">;
  root?: ThemeRoot;
  frame?: RequestFrame;
}

/** 现在画在页面上的主题；`null` = 还没画过。 */
let current: ResolvedTheme | null = null;
const listeners = new Set<() => void>();

function publish(next: ResolvedTheme): void {
  current = next;
  for (const listener of listeners) listener();
}

/**
 * 启动时最先调（还没读 app.toml）：按系统明暗先把内置 crew 画上，`app.toml` 还没读到时页面也有颜色。
 * 不经过 IPC、不告诉外壳：外壳的首帧底色有自己的来源（`ui_theme_seen`）。
 */
export function paintSystemTheme(root: ThemeRoot = document.documentElement, systemDark = systemTheme() === "dark"): void {
  const next = resolveTheme("system", systemDark);
  applyTheme(root, next, null, requestAnimationFrame);
  publish(next);
}

/**
 * 订阅系统明暗、app.toml 的 `ui.theme`，任何一样变了就重新选主题；画出来和上次不同才写页面，明暗变了才告诉外壳。
 * 第一次（启动时，窗口还没显示）直接写、不挂过渡抑制。返回退订。
 */
export function watchTheme(deps: ThemeWatchDeps): () => void {
  const config = deps.config ?? appConfigStore();
  const media = deps.media ?? window.matchMedia(LIGHT_QUERY);
  const root = deps.root ?? document.documentElement;
  const frame = deps.frame ?? requestAnimationFrame;
  let told: Appearance | null = null;
  let first = true;

  const update = (): void => {
    const next = resolveTheme(themeChoiceOf(config.state().values), !media.matches);
    if (first || current === null || !sameTheme(current, next)) {
      applyTheme(root, next, first ? null : current, frame);
      publish(next);
    }
    first = false;
    if (told !== next.appearance) {
      told = next.appearance;
      deps.setUiTheme(next.appearance);
    }
  };

  update();
  const stopConfig = config.subscribe(update);
  media.addEventListener("change", update);
  return () => {
    stopConfig();
    media.removeEventListener("change", update);
  };
}

function subscribeCurrent(listener: () => void): () => void {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

/** 现在画着的主题；`watchTheme` 还没跑过时按系统明暗取内置 crew（只有测试和极早的渲染会走到）。 */
export function currentTheme(): ResolvedTheme {
  return current ?? CREW[systemTheme()];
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

/** 现在生效的明暗（所选主题的 `appearance`，只读）：跟着 `watchTheme` 走，系统或设置变了会重画。 */
export function useTheme(): Theme {
  return useSyncExternalStore(subscribeCurrent, () => currentTheme().appearance);
}
