// 浏览器自带的整页行为（用户 2026-12-02：「二指往下拉，我居然可以把整个内部窗口移动」，
// 「没有把浏览器的味道去掉」）。纯函数：`useKeyDispatch` 把事件和处境传进来，这里只说该不该拦。
//
// 拦掉的是宿主 WebView（WebView2 / WebKitGTK / Chromium）的行为，不是应用的：整页缩放、刷新、
// 后退、Backspace 后退、查找条、把文件拖进窗口打开、拖链接 / 图片。终端自己的缩放（Ctrl+滚轮 / Ctrl+±）
// 仍由 `bindings.ts` 的 `captureCommand` 先接走（吞掉），这里只管没有命令接手的键。
//
// 哪些键算宿主手势写在 `keymap/commands.ts` 的 `HOST_GESTURES`（固定表，不看键表：用户改掉或解绑缩放命令后，
// 终端里的 `Ctrl+=` 照样不让 WebView 整页缩放，PLAN §4.39.5）。

import { strokeOf } from "../keymap/chord.ts";
import { hostGestureOf, type HostGesture } from "../keymap/commands.ts";
import type { KeyContext, KeyLike } from "./bindings.ts";

/** 宿主会做、而应用不想要的动作。 */
export type BrowserGesture = HostGesture;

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
 * 冒泡阶段看到的事件：捕获阶段只为拦宿主手势而 `preventDefault` 的（`hostOnly`），冒泡阶段不能当成「编辑器、
 * 控件已经处理过」——否则用户把 `Ctrl+F` 绑给 `focus_search`、`F3` 绑给 `help`、`Ctrl+G` 绑给 `save` 后，
 * 宿主照拦、命令却不跑（评审 crew-rs#439 P0-1；F5、Ctrl+R、Backspace 原来就有同样的漏法）。CodeMirror 不处理
 * 已 `defaultPrevented` 的键，所以被宿主拦过的键不会有编辑器先处理。只拷判断用的字段（DOM 事件的字段在原型上）。
 */
export function bubbleView(event: KeyLike, hostOnly: boolean): KeyLike {
  const { key, code, ctrlKey, metaKey, altKey, shiftKey, isComposing, defaultPrevented } = event;
  const view: KeyLike = { key, code, ctrlKey, metaKey, altKey, shiftKey, defaultPrevented: defaultPrevented && !hostOnly };
  if (isComposing !== undefined) view.isComposing = isComposing;
  return view;
}

/**
 * 这次按键会不会触发宿主的整页行为（键见 `HOST_GESTURES`）。返回 null = 放给页面。
 *
 * - 缩放：缩放命令的默认键加带 Shift 的几种，**一直**拦，不看有没有终端：命令接走时 `captureOutcome` 已经先
 *   返回 `swallow`，不会拦两次；命令改了键或解绑以后，这些键也不让宿主整页缩放（PLAN §4.39.5）。
 * - 刷新：F5（含 Ctrl+F5 / Shift+F5）与 `Ctrl+R` / `Ctrl+Shift+R`（macOS `Cmd+R`）。桌面外壳没有
 *   地址栏，刷新是丢掉当前页面状态的入口（Commander 2026-12-02 拍板拦掉）。
 * - 后退：`Alt+←` / `Alt+→`；`hooks.ts` 只用 `replaceState` 写 hash，历史里没有应用的页面，后退
 *   只会离开当前内容。可编辑区例外：CodeMirror 在 Linux / Windows 把 `Alt+←/→` 绑成按词移动光标，
 *   它自己处理时 `preventDefault`，宿主不会后退；这里返回 null 让它拿到事件。
 * - Backspace：焦点不在输入区时，旧浏览器会当后退。拦下不影响编辑。
 * - 查找：`Ctrl+F`、`Ctrl+G`、`Ctrl+Shift+G`、`F3`、`Shift+F3`（macOS `Cmd`），**一直**拦，不看焦点、弹层、键表：
 *   `Ctrl+Shift+G` 是 `open_flow` 的默认键，弹层开着、命令解绑或改键、输入法组字时命令不接，漏给宿主就弹出查找条
 *   （crew-rs#439）。编辑器没装 `@codemirror/search`，这些键在 CodeMirror 里本来就没有绑定。
 */
export function browserGesture(event: KeyLike, ctx: KeyContext): BrowserGesture | null {
  // 组字中命令一概不认（`strokeOf` 没有候选）；宿主手势不是命令，键漏下去一样会让宿主动作（crew-rs#439），
  // 所以这里按不在组字认键（不展开事件：DOM 事件的字段在原型上）。
  const { key, code, ctrlKey, metaKey, altKey, shiftKey } = event;
  const gesture = hostGestureOf(strokeOf({ key, code, ctrlKey, metaKey, altKey, shiftKey }), ctx.keymap.platform);
  if (gesture === "history") return ctx.target === "editable" ? null : "history";
  if (gesture === "backspace") return editsText(ctx) ? null : "backspace";
  return gesture;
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
