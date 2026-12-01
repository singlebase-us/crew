// 按键 → 命令（PLAN §4.26「快捷键」）。纯函数：只看事件里的几个字段和调用方给的上下文，不碰 DOM。
//
// 分两个阶段，和改之前各处监听的阶段一致：
// - 捕获阶段（`captureCommand`）：要从终端手里抢下来的组合键，比 xterm 的文本框早，拦下后它收不到。
//   现在只有缩放（Ctrl/Cmd + = - 0），工作区的 Ctrl+Shift+T 等以后也放这里。
// - 冒泡阶段（`bubbleCommands`）：应用的快捷键（保存、`/` `?` `j` `k`、Esc），编辑器、弹层、右键菜单
//   先处理过的（`defaultPrevented`）不抢。
//
// 这个目录不 import `web/src` 里的任何东西（`web/src/arch.test.ts` 检查）：命令是什么意思、谁来执行，
// 由 `App.tsx` 决定。

export type ZoomAction = "in" | "out" | "reset";

export type Command =
  /** 缩放全部终端的字号（§4.23 第 13 条）。 */
  | { kind: "zoom"; action: ZoomAction }
  /** 交给当前内容：员工页保存文档；终端不处理（不拦，发给程序）。 */
  | { kind: "save" }
  /** `/`：聚焦员工搜索框。 */
  | { kind: "focus-search" }
  /** 搜索框里的 Esc：让出焦点。 */
  | { kind: "search-escape" }
  /** 搜索框里的 Enter：进第一个可见员工并让出焦点。 */
  | { kind: "search-enter" }
  /** `?`：快捷键帮助。 */
  | { kind: "help" }
  /** `j` / `k`：选下一个 / 上一个员工。 */
  | { kind: "staff-step"; step: 1 | -1 }
  /** 没被别处处理的 Esc：交给当前内容（协作图退出铺满）。 */
  | { kind: "escape" }
  /** Ctrl+Shift+W（Cmd+Shift+W）：关闭聚焦的格子（查看格只断开，PLAN §4.26）。 */
  | { kind: "close-pane" };

/** 判断要用的键盘事件字段（`KeyboardEvent` 天然满足）。 */
export interface KeyLike {
  key: string;
  code: string;
  ctrlKey: boolean;
  metaKey: boolean;
  altKey: boolean;
  shiftKey: boolean;
  defaultPrevented: boolean;
}

/** 事件发生时的处境，由 `useKeyDispatch` 从 DOM 读出来。 */
export interface KeyContext {
  /** macOS：缩放用 Cmd 而不是 Ctrl。 */
  mac: boolean;
  /** 有弹层开着：应用快捷键全让给弹层。 */
  dialogOpen: boolean;
  /** 焦点在哪：员工搜索框、别的输入控件（含终端的文本框）、可编辑区域、其它。 */
  target: "search" | "field" | "editable" | "other";
  /** 有终端在显示：只有这时才拦缩放热键（别的页面上 Ctrl+= 仍是浏览器的整页缩放）。 */
  zoomActive: boolean;
  /** 工作区里有聚焦的格子：只有这时才拦 Ctrl+Shift+W（否则留给浏览器关标签页）。 */
  paneActive: boolean;
}

/**
 * 缩放热键：`Ctrl+=` / `Ctrl++` 放大、`Ctrl+-` 缩小、`Ctrl+0` 复位；macOS 上是 Cmd。小键盘的
 * `+` `-` `0` 也算。按 `key` 和 `code` 都认：`Ctrl++` 在美式键盘上是 `Shift+=`，别的布局 `code` 会变。
 */
export function zoomAction(event: Omit<KeyLike, "defaultPrevented" | "shiftKey">, mac: boolean): ZoomAction | null {
  const mod = mac ? event.metaKey && !event.ctrlKey : event.ctrlKey && !event.metaKey;
  if (!mod || event.altKey) return null;
  if (event.key === "=" || event.key === "+" || event.code === "Equal" || event.code === "NumpadAdd") return "in";
  if (event.key === "-" || event.key === "_" || event.code === "Minus" || event.code === "NumpadSubtract") return "out";
  if (event.key === "0" || event.code === "Digit0" || event.code === "Numpad0") return "reset";
  return null;
}

/**
 * 捕获阶段的命令：拦下后不再发给终端，也不让 WebView 做整页缩放 / 关标签页。传统编码里 Ctrl+Shift+W 与
 * Ctrl+W 是同一个字节，Ctrl+W 照常发给程序（§4.26 快捷键表）。
 */
export function captureCommand(event: KeyLike, ctx: KeyContext): Command | null {
  const mod = ctx.mac ? event.metaKey && !event.ctrlKey : event.ctrlKey && !event.metaKey;
  if (ctx.paneActive && mod && event.shiftKey && !event.altKey && (event.code === "KeyW" || event.key.toLowerCase() === "w")) {
    return { kind: "close-pane" };
  }
  if (!ctx.zoomActive) return null;
  const action = zoomAction(event, ctx.mac);
  return action === null ? null : { kind: "zoom", action };
}

/** 冒泡阶段的命令，按顺序执行；可能有两条（搜索框里的 Esc 同时也是 `escape`）。 */
export function bubbleCommands(event: KeyLike, ctx: KeyContext): Command[] {
  const commands: Command[] = [];
  // 弹层、编辑器先处理过的 Esc 不抢；弹层开着时 Esc 照旧也交出去（改之前协作图的 Esc 监听不看弹层）。
  if (event.key === "Escape" && !event.defaultPrevented) commands.push({ kind: "escape" });
  if (ctx.dialogOpen) return commands;
  const mod = event.ctrlKey || event.metaKey;
  // Ctrl/⌘+S 是全局的：焦点在员工列表或搜索框里也保存当前文档（旧版行为）。
  // 编辑器自己处理过的 Ctrl/⌘+S 已经 preventDefault，不要再存一遍。
  if (mod && !event.altKey && !event.defaultPrevented && (event.key === "s" || event.key === "S")) {
    commands.push({ kind: "save" });
    return commands;
  }
  if (mod || event.altKey) return commands;
  if (ctx.target === "editable") return commands;
  if (ctx.target === "search") {
    if (event.key === "Escape") commands.push({ kind: "search-escape" });
    else if (event.key === "Enter") commands.push({ kind: "search-enter" });
    return commands;
  }
  if (ctx.target === "field") return commands;
  if (event.key === "/") commands.push({ kind: "focus-search" });
  else if (event.key === "?") commands.push({ kind: "help" });
  else if (event.key === "j") commands.push({ kind: "staff-step", step: 1 });
  else if (event.key === "k") commands.push({ kind: "staff-step", step: -1 });
  return commands;
}

/**
 * 执行成功之后要不要 `preventDefault`。缩放在捕获阶段另外处理（总是拦）；`/` 不拦的话会把斜杠打进
 * 刚聚焦的搜索框；保存不拦的话浏览器会弹「另存为」。
 */
export function prevents(command: Command): boolean {
  return command.kind === "save" || command.kind === "focus-search" || command.kind === "zoom" || command.kind === "close-pane";
}

/** 滚轮带这个修饰键才算缩放。macOS 触控板的双指捏合也是带 ctrlKey 的滚轮事件，一并当缩放。 */
export function wheelZooms(event: { ctrlKey: boolean; metaKey: boolean }, mac: boolean): boolean {
  return event.ctrlKey || (mac && event.metaKey);
}

/** 滚轮多少像素算缩放一步：鼠标滚一格约 100 px（Chromium），触控板的小步累积起来再算。 */
export const WHEEL_STEP_PX = 100;
const WHEEL_LINE_PX = 40;

/**
 * `Ctrl+滚轮` 的累积：返回新的累积量和这次要缩放几步（正 = 放大，即向上滚）。
 * `deltaMode` 1 是按行（Firefox 式），折成像素再算；2（按页）当一步。
 */
export function wheelZoom(carry: number, deltaY: number, deltaMode: number): { carry: number; steps: number } {
  if (deltaMode === 2) return { carry: 0, steps: deltaY < 0 ? 1 : deltaY > 0 ? -1 : 0 };
  const total = carry - deltaY * (deltaMode === 1 ? WHEEL_LINE_PX : 1);
  const steps = Math.trunc(total / WHEEL_STEP_PX);
  return { carry: total - steps * WHEEL_STEP_PX, steps };
}
