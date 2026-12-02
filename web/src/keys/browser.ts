// 浏览器自带的整页行为（用户 2026-12-02：「二指往下拉，我居然可以把整个内部窗口移动」，
// 「没有把浏览器的味道去掉」）。纯函数：`useKeyDispatch` 把事件和处境传进来，这里只说该不该拦。
//
// 拦掉的是宿主 WebView（WebView2 / WebKitGTK / Chromium）的行为，不是应用的：整页缩放、刷新、
// 后退、Backspace 后退、把文件拖进窗口打开、拖链接 / 图片。终端自己的缩放（Ctrl+滚轮 / Ctrl+±）
// 仍由 `bindings.ts` 的 `captureCommand` 先接走，这里只在没有终端接手时补上。

import { zoomAction, type KeyContext, type KeyLike } from "./bindings.ts";

/** 宿主会做、而应用不想要的动作。 */
export type BrowserGesture = "zoom" | "reload" | "history" | "backspace";

/** 输入区：这些地方 Backspace 是编辑，不能拦（其余按键照拦）。 */
function editsText(ctx: KeyContext): boolean {
  return ctx.target === "editable" || ctx.target === "field" || ctx.target === "search";
}

/**
 * 捕获阶段的处置：应用命令吞掉（`swallow`），宿主手势只 `preventDefault`（`prevent`），其余放行
 * （`pass`）。不能对宿主手势 `stopPropagation`——终端（xterm 的 textarea）和编辑器（CodeMirror）
 * 要在同一个事件里拿到 Ctrl+R、Alt+←、F5，`stopPropagation` 会让终端收不到 `\x12`、`\x1b[1;3D`。
 * 只 `preventDefault` 时宿主照样不刷新 / 不后退（复审 2026-12-02 用真实 xterm 实测）。
 */
export type CaptureOutcome = "swallow" | "prevent" | "pass";
export function captureOutcome(handled: boolean, event: KeyLike, ctx: KeyContext): CaptureOutcome {
  if (handled) return "swallow";
  return browserGesture(event, ctx) === null ? "pass" : "prevent";
}

/**
 * 这次按键会不会触发宿主的整页行为。返回 null = 放给页面。
 *
 * - 缩放：和终端缩放同一组键（`Ctrl/Cmd + = - 0`）。终端聚焦时 `captureCommand` 已经接走，
 *   这里不再重复拦——否则滚轮 / 按键缩放会先被拦一次。
 * - 刷新：F5（含 Ctrl+F5 / Shift+F5）与 `Ctrl+R` / `Ctrl+Shift+R`（macOS `Cmd+R`）。桌面外壳没有
 *   地址栏，刷新是丢掉当前页面状态的入口（Commander 2026-12-02 拍板拦掉）。
 * - 后退：`Alt+←` / `Alt+→`；`hooks.ts` 只用 `replaceState` 写 hash，历史里没有应用的页面，后退
 *   只会离开当前内容。可编辑区例外：CodeMirror 在 Linux / Windows 把 `Alt+←/→` 绑成按词移动光标，
 *   它自己处理时 `preventDefault`，宿主不会后退；这里返回 null 让它拿到事件。
 * - Backspace：焦点不在输入区时，旧浏览器会当后退。拦下不影响编辑。
 */
export function browserGesture(event: KeyLike, ctx: KeyContext): BrowserGesture | null {
  const mod = ctx.mac ? event.metaKey && !event.ctrlKey : event.ctrlKey && !event.metaKey;
  const altArrow = event.altKey && (event.key === "ArrowLeft" || event.key === "ArrowRight");
  if (altArrow) return ctx.target === "editable" ? null : "history";
  if (event.key === "F5") return "reload";
  if (mod && !event.altKey && (event.key === "r" || event.key === "R")) return "reload";
  const action = zoomAction(event, ctx.mac);
  if (action !== null) return ctx.zoomActive ? null : "zoom";
  if (event.key === "Backspace" && !event.ctrlKey && !event.metaKey && !event.altKey && !editsText(ctx)) return "backspace";
  return null;
}

/**
 * 这次拖放带的是操作系统里的文件吗（`dataTransfer.types`）。带文件的拖放默认会让 WebView 打开
 * 文件、离开 crew，所以 window 上的 dragover / drop 对它 `preventDefault`；应用自己的行 / 标签页 /
 * 面板拖放与终端里选中文字的拖放不带 `Files`，照常。
 */
export function isFileDrag(types: readonly string[]): boolean {
  return types.includes("Files") || types.includes("application/x-moz-file");
}

/** 判断拖拽起点用的最小形状：`Element.closest` 在 DOM 里查，测试里用假的实现。 */
export interface DragTarget {
  closest(selector: string): unknown;
}

/**
 * 拖这个目标会不会拖走宿主的链接 / 图片（拖出去是浏览器的味道）。应用自己的 `draggable`
 * 行、标签页、面板标题栏不是 `a[href]` / `img`，不受影响。
 */
export function dragsBrowserPayload(target: DragTarget | null): boolean {
  if (target === null) return false;
  return target.closest("a[href], img") !== null;
}
