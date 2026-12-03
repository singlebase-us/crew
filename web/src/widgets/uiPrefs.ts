// 界面字体与缩放（设置页「界面」，用户 2026-12-03）：存 localStorage（同别的偏好，`i18n/prefs.ts`），
// 改了立刻套到整页。字体只存一个族名，套的时候接上默认回退栈（`fonts.ts`）；缩放用 WebView 自己的缩放，
// 整页（含终端）一起变，同 VS Code 的 `window.zoomLevel`。

import { useSyncExternalStore } from "react";
import { setPageZoom } from "../api/ipc";
import { readPref, writePref } from "../i18n/prefs";
import { DEFAULT_UI_STACK, fontStack, isFamilyName, parseZoom, stepZoom } from "./fonts";

export const UI_FONT_KEY = "crew-ui-font";
export const UI_ZOOM_KEY = "crew-ui-zoom";

export interface UiPrefs {
  /** 界面字体族名；`""` = 默认。 */
  font: string;
  /** 缩放倍数，`ZOOM_STEPS` 里的一个。 */
  zoom: number;
}

function load(): UiPrefs {
  const font = readPref(UI_FONT_KEY);
  return { font: isFamilyName(font) ? font : "", zoom: parseZoom(readPref(UI_ZOOM_KEY)) };
}

let current: UiPrefs | null = null;
const listeners = new Set<() => void>();

function snapshot(): UiPrefs {
  current ??= load();
  return current;
}

function subscribe(listener: () => void): () => void {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

function applyFont(font: string): void {
  // CSSOM 改变量，不写 style 属性：CSP 不放行内联样式。
  if (font === "") document.documentElement.style.removeProperty("--ui");
  else document.documentElement.style.setProperty("--ui", fontStack(font, DEFAULT_UI_STACK));
}

async function applyZoom(zoom: number): Promise<void> {
  try {
    if (await setPageZoom(zoom)) return;
  } catch (err) {
    console.warn("crew: cannot set the page zoom", err);
    return;
  }
  // 不在外壳里（开发时浏览器里的 mock）：退回 CSS zoom。
  document.documentElement.style.setProperty("zoom", zoom === 1 ? "" : String(zoom));
}

/** 启动时（首帧之前）套上存下的字体与缩放。 */
export async function applyStoredUiPrefs(): Promise<void> {
  const prefs = snapshot();
  applyFont(prefs.font);
  if (prefs.zoom !== 1) await applyZoom(prefs.zoom);
}

function store(next: UiPrefs): void {
  const before = snapshot();
  if (next.font === before.font && next.zoom === before.zoom) return;
  current = next;
  writePref(UI_FONT_KEY, next.font === "" ? null : next.font);
  writePref(UI_ZOOM_KEY, next.zoom === 1 ? null : String(next.zoom));
  if (next.font !== before.font) applyFont(next.font);
  if (next.zoom !== before.zoom) void applyZoom(next.zoom);
  for (const listener of listeners) listener();
}

export function setUiFont(font: string): void {
  store({ ...snapshot(), font: isFamilyName(font) ? font : "" });
}

export function setUiZoom(zoom: number): void {
  store({ ...snapshot(), zoom: parseZoom(String(zoom)) });
}

/** 快捷键（`Ctrl+=` / `Ctrl+-` / `Ctrl+0`，终端以外）走这里。 */
export function stepUiZoom(action: "in" | "out" | "reset", steps = 1): void {
  let zoom = snapshot().zoom;
  for (let i = 0; i < steps; i++) zoom = stepZoom(zoom, action);
  setUiZoom(zoom);
}

export function useUiPrefs(): UiPrefs {
  return useSyncExternalStore(subscribe, snapshot);
}
