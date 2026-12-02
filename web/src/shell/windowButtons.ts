// 桌面 app 的窗口按钮（PLAN §4.12「窗口控制」，2026-12-02 用户拍板：不要系统边框，
// 标题栏与按钮由网页自己画，跟随 crew 的深浅色）。
//
// 只有桌面外壳里的 `crew` 窗口才画：外壳经 `initialization_script` 往页面放一份冻结的
// `window.__CREW_DESKTOP__ = {location, switch, frame: "custom"}`（`desktop/src/page.rs`），
// 浏览器直接打开 serve 页面时没有这份数据，按钮与拖动区都不出现——不给用户看按了没用的东西。
//
// 判断写成纯函数，`windowButtons.test.ts` 直接测；React 组件只负责画。

/** 外壳注入的全局名（`desktop/src/page.rs`、`web/src/pages/desktopShell.ts`）。 */
export const FRAME_KEY = "__CREW_DESKTOP__";

/** 窗口按钮调用的三个方法，来自 `@tauri-apps/api/window` 的 `getCurrentWindow()`。 */
export interface WindowApi {
  minimize(): unknown;
  toggleMaximize(): unknown;
  close(): unknown;
}

/** 外壳是否声明「这个窗口没有系统边框」。 */
export function customFrame(value: unknown): boolean {
  if (typeof value !== "object" || value === null) return false;
  return (value as { frame?: unknown }).frame === "custom";
}

/** 从 Tauri 的全局对象里取当前窗口；形状不对就当没有（旧外壳、注入被挡）。 */
export function windowApi(tauri: unknown): WindowApi | null {
  if (typeof tauri !== "object" || tauri === null) return null;
  const win = (tauri as { window?: { getCurrentWindow?: unknown } }).window;
  if (typeof win !== "object" || win === null) return null;
  if (typeof win.getCurrentWindow !== "function") return null;
  let current: unknown;
  try {
    current = win.getCurrentWindow();
  } catch {
    return null;
  }
  if (typeof current !== "object" || current === null) return null;
  const api = current as Record<string, unknown>;
  if (
    typeof api.minimize !== "function" ||
    typeof api.toggleMaximize !== "function" ||
    typeof api.close !== "function"
  ) {
    return null;
  }
  return api as unknown as WindowApi;
}

/**
 * 要画的窗口按钮；`null` = 不画（浏览器、或外壳没声明自定义边框）。
 * 两个条件都要满足：外壳说了「无系统边框」，且窗口 API 真的在。
 */
export function windowButtons(frame: unknown, tauri: unknown): WindowApi | null {
  if (!customFrame(frame)) return null;
  return windowApi(tauri);
}

/**
 * 顶栏 / 左栏顶部要不要当窗口拖动区。
 *
 * `deep` = 整棵子树都算（Tauri 注入的 `drag.js` 会跳过可点元素）；`undefined` = 浏览器，不加属性。
 * 标签条自己带 `data-tauri-drag-region="false"`：标签要能点、能用 HTML5 拖着重排，不能被窗口
 * 拖动抢走（`drag.js` 对 `mousedown` 会 `preventDefault`，那会连 `dragstart` 一起断掉）。
 */
export function dragRegion(frame: unknown, tauri: unknown): "deep" | undefined {
  return windowButtons(frame, tauri) === null ? undefined : "deep";
}

/** 三个按钮的提示文字（英文是源，中文来自词典）。 */
export function buttonLabels(t: (key: string) => string): {
  minimize: string;
  maximize: string;
  close: string;
} {
  return {
    minimize: t("Minimize"),
    maximize: t("Maximize"),
    close: t("Close"),
  };
}
