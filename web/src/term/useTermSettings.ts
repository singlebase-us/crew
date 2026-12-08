// 终端设置在本机的读取口：值来自 `prefs/store` 的 app.toml 视图，热键缩放的增量来自
// localStorage 的 `crew-term-zoom`（§4.36.7：它不属于 app.toml）。
//
// 改设置时先生效再排队写（store 的 `change` 就是这么做的）；写文件失败由 store 弹 toast 并回读。

import { useCallback, useSyncExternalStore } from "react";
import { readPref, writePref } from "../i18n/prefs";
import { appConfigStore } from "../prefs/store";
import type { SettingsValues } from "../prefs/appToml";
import { migrateFontList } from "../widgets/fonts";
import {
  TERM_ZOOM_KEY,
  isLegacyFontList,
  terminalOf,
  termChanges,
  type TermSettings,
} from "./settings";

/** 设置页与热键都走这一个入口：把上一次的设置交给它，返回下一次的。 */
type TermUpdate = (previous: TermSettings) => TermSettings;
/** `useTermSettings` 给的回调：接一个 `TermUpdate`。 */
type SetTermSettings = (next: TermUpdate) => void;

let zoomValue: number | null = null;
let cached: TermSettings | null = null;
let cachedValues: SettingsValues | null = null;
let cachedZoom = Number.NaN;
const listeners = new Set<() => void>();

/** 存过的缩放增量：整数磅数，读坏了当 0（没有缩放）。 */
function storedZoom(): number {
  if (zoomValue === null) {
    const raw = readPref(TERM_ZOOM_KEY);
    const parsed = raw === null || raw === "" ? Number.NaN : Number(raw);
    zoomValue = Number.isFinite(parsed) ? Math.round(parsed) : 0;
  }
  return zoomValue;
}

/** app.toml 的值 + 缩放增量 → 当前设置；同一份值要给出同一个对象（`useSyncExternalStore` 的规矩）。 */
export function snapshot(): TermSettings {
  const { values } = appConfigStore().state();
  const zoom = storedZoom();
  if (cached === null || cachedValues !== values || cachedZoom !== zoom) {
    cached = terminalOf(values, zoom);
    cachedValues = values;
    cachedZoom = zoom;
  }
  return cached;
}

function subscribe(listener: () => void): () => void {
  listeners.add(listener);
  const off = appConfigStore().subscribe(listener);
  return () => {
    listeners.delete(listener);
    off();
  };
}

/**
 * 旧版存整串 font-family（`"'Fira Code', monospace"`）：读到字体表后收成一个装得上的族名写回去
 * （§4.36.2 `terminal.font_family`）。字体表为空（列不出）时先不动。
 */
export function migrateTermFont(installed: readonly string[], renders: (name: string) => boolean): void {
  if (installed.length === 0) return;
  const settings = snapshot();
  if (!isLegacyFontList(settings.fontFamily)) return;
  const family = migrateFontList(settings.fontFamily, installed, renders);
  // 一个都对不上时 `migrateFontList` 返回 `""`：照写（= 用默认字体栈），不能把旧整串一直留在文件里。
  if (family === settings.fontFamily) return;
  appConfigStore().change({ "terminal.font_family": family });
}

function update(next: TermUpdate): void {
  const before = snapshot();
  const after = next(before);
  if (after === before) return;
  if (after.zoom !== before.zoom) {
    zoomValue = after.zoom;
    writePref(TERM_ZOOM_KEY, after.zoom === 0 ? null : String(after.zoom));
  }
  const changes = termChanges(before, after);
  if (Object.keys(changes).length > 0) appConfigStore().change(changes);
  // 缩放不进 app.toml，store 不会通知；这里补一次，让所有读设置的地方重新取。
  if (after.zoom !== before.zoom) for (const listener of listeners) listener();
}

export function useTermSettings(): [TermSettings, SetTermSettings] {
  const settings = useSyncExternalStore(subscribe, snapshot);
  const setSettings = useCallback<SetTermSettings>((next) => update(next), []);
  return [settings, setSettings];
}
