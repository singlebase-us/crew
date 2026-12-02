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

/**
 * 窗口按钮用到的四个方法，来自 `window.__TAURI__.window.getCurrentWindow()`。都是 IPC，返回 Promise；
 * 类型写成 `unknown`，因为页面不引 `@tauri-apps/api`，形状由 `windowApi()` 在运行时核对。
 */
export interface WindowApi {
  minimize(): unknown;
  toggleMaximize(): unknown;
  close(): unknown;
  isMaximized(): unknown;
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
    typeof api.close !== "function" ||
    typeof api.isMaximized !== "function"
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

/**
 * 按一下窗口按钮：调 IPC，失败只记到控制台。按钮没有别的地方能报错，而一个没接住的 rejected
 * Promise 会变成 `unhandledrejection`；常见原因是权限被拒（`desktop/capabilities/crew.json` 少了一项）。
 */
export function press(action: () => unknown): Promise<void> {
  return Promise.resolve()
    .then(action)
    .then(
      () => undefined,
      (error: unknown) => {
        console.warn("window control failed", error);
      },
    );
}

/**
 * 问外壳窗口是不是最大化；出错（权限、窗口已关）给 `null`，调用方保持原样。
 * 最大化可以来自按钮以外的地方（双击拖动区、Win+↑、贴靠），所以按钮的样子只能问出来，不能自己记。
 */
export function readMaximized(win: WindowApi): Promise<boolean | null> {
  return Promise.resolve()
    .then(() => win.isMaximized())
    .then(
      (value) => (typeof value === "boolean" ? value : null),
      () => null,
    );
}

/**
 * 三个按钮的提示文字（英文是源，中文来自词典）。最大化按钮在窗口已最大化时叫「还原」，
 * 与 Windows 自己的标题栏一致。
 */
export function buttonLabels(
  t: (key: string) => string,
  maximized: boolean,
): {
  minimize: string;
  maximize: string;
  close: string;
} {
  return {
    minimize: t("Minimize"),
    maximize: maximized ? t("Restore") : t("Maximize"),
    close: t("Close"),
  };
}
