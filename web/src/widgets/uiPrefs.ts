// 界面字体与缩放在本机的读取口（PLAN §4.36.2 `ui.font`、`ui.zoom`）：值来自 `prefs/store` 的 app.toml
// 视图。改的时候先在本机生效再排队写（store 的 `change`）；`ui.zoom` 只在 `ZOOM_STEPS` 的档位里。
//
// 缩放优先让外壳改 WebView 自己的缩放（`api/ipc.ts` 的 `setPageZoom`），拿不到（不是外壳、外壳没放开）
// 再退回 CSS `zoom`：两条路都不影响终端字号的换算（那是 `TermSettings` 的事）。

import { useSyncExternalStore } from "react";
import { setPageZoom } from "../api/ipc.ts";
import { type SettingsValues, ZOOM_STEPS } from "../prefs/appToml.ts";
import { appConfigStore, type ConfigState } from "../prefs/store.ts";
import { DEFAULT_UI_STACK, fontStack, isFamilyName, parseZoom, stepZoom } from "./fonts.ts";

export interface UiPrefs {
  /** 一个族名；`""` = 默认字体栈。 */
  font: string;
  /** `ZOOM_STEPS` 里的一档。 */
  zoom: number;
}

export function uiPrefsOf(values: SettingsValues): UiPrefs {
  return { font: values["ui.font"], zoom: values["ui.zoom"] };
}

/** 老读法：本地存的值（迁移用，§4.36.7）。 */
export function storedUiPrefs(font: string | null, zoom: string | null): UiPrefs {
  return { font: isFamilyName(font) ? font : "", zoom: parseZoom(zoom) };
}

function applyFont(font: string): void {
  const root = document.documentElement;
  if (font === "") root.style.removeProperty("--ui");
  else root.style.setProperty("--ui", fontStack(font, DEFAULT_UI_STACK));
}

/** 连同 `zoom: 1` 一起设：外壳的 WebView 缩放是相对它自己的，不设就一直留着上一次的倍数。 */
async function applyZoom(zoom: number): Promise<void> {
  const ok = await setPageZoom(zoom);
  if (ok) return;
  document.documentElement.style.zoom = zoom === 1 ? "" : String(zoom);
}

let applied: UiPrefs | null = null;

/** 把界面字体与缩放套到页面上（一样的不重复套）。 */
export function applyUiPrefs(prefs: UiPrefs): void {
  if (applied !== null && applied.font === prefs.font && applied.zoom === prefs.zoom) return;
  applied = prefs;
  applyFont(prefs.font);
  void applyZoom(prefs.zoom);
}

/** 启动时套一次，之后跟着 store 走（含 `app-config-changed` 时的手改文件）。返回退订。 */
export function watchUiPrefs(): () => void {
  const store = appConfigStore();
  applyUiPrefs(uiPrefsOf(store.state().values));
  return store.subscribe(() => applyUiPrefs(uiPrefsOf(store.state().values)));
}

export function setUiFont(font: string): void {
  appConfigStore().change({ "ui.font": isFamilyName(font) ? font : "" });
}

export function setUiZoom(zoom: number): void {
  const step = (ZOOM_STEPS as readonly number[]).includes(zoom) ? zoom : 1;
  appConfigStore().change({ "ui.zoom": step });
}

/** 热键缩放：`in`/`out` 走一档或多档，`reset` 回到 100%。 */
export function stepUiZoom(action: "in" | "out" | "reset", steps = 1): void {
  let zoom = uiPrefsOf(appConfigStore().state().values).zoom;
  for (let i = 0; i < Math.max(1, steps); i += 1) zoom = stepZoom(zoom, action);
  setUiZoom(zoom);
}

/** `useSyncExternalStore` 要求取快照的函数在没变化时返回同一个对象，所以按视图对象缓存一份。 */
let cachedView: ConfigState | null = null;
let cachedPrefs: UiPrefs = { font: "", zoom: 1 };

function snapshot(): UiPrefs {
  const state = appConfigStore().state();
  if (state !== cachedView) {
    cachedView = state;
    cachedPrefs = uiPrefsOf(state.values);
  }
  return cachedPrefs;
}

export function useUiPrefs(): UiPrefs {
  return useSyncExternalStore(appConfigStore().subscribe, snapshot);
}
