// 按键 → 命令（PLAN §4.26「快捷键」）。纯函数：只看事件里的几个字段和调用方给的上下文，不碰 DOM。
//
// 分两个阶段，和改之前各处监听的阶段一致：
// - 捕获阶段（`captureCommand`）：要从终端手里抢下来的组合键，比 xterm 的文本框早，拦下后它收不到。
//   缩放（Ctrl/Cmd + = - 0）、Ctrl+Shift+W（关闭聚焦格子）、Ctrl+Tab / Ctrl+Shift+Tab（换标签页）、
//   Ctrl+Shift+T（新标签页 + 新 shell）、Ctrl+\（向右拆一格）、Ctrl+1…8（聚焦第 N 格）、
//   Ctrl+Alt+方向键（把聚焦格移到那一侧）。组合键前缀（chord）`Ctrl+K` 之后的第二个键由
//   `chordStep` 算，`useKeyDispatch` 负责前缀的超时（`CHORD_TIMEOUT_MS`）。
// - 冒泡阶段（`bubbleCommands`）：应用的快捷键（保存、`/` `?` `j` `k`、Esc），编辑器、弹层、右键菜单
//   先处理过的（`defaultPrevented`）不抢。
//
// 这个目录不 import `web/src` 里的任何东西（`web/src/arch.test.ts` 检查）：命令是什么意思、谁来执行，
// 由 `App.tsx` 决定。

export type ZoomAction = "in" | "out" | "reset";

export type Command =
  /** 缩放全部终端的字号（§4.23 第 13 条）。 */
  | { kind: "zoom"; action: ZoomAction }
  /** 终端以外的缩放键：整个界面的缩放（设置页「缩放」，同 VS Code 的 window.zoomLevel）。 */
  | { kind: "ui-zoom"; action: ZoomAction }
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
  /** `j` / `k`：左栏员工列表的高亮移到下一个 / 上一个（只移高亮，不打开，交互模型 v2 O3）。 */
  | { kind: "staff-step"; step: 1 | -1 }
  /** 焦点在左栏员工列表里（不在控件上）时的 Enter：打开那个员工（O3，同 O2：开着就跳过去，没开就新开标签页）。 */
  | { kind: "staff-open" }
  /** 没被别处处理的 Esc：交给当前内容（协作图退出铺满）。 */
  | { kind: "escape" }
  /** Ctrl+Shift+W（Cmd+Shift+W）：关闭聚焦的格子（查看格只断开，PLAN §4.26）。 */
  | { kind: "close-pane" }
  /** Ctrl+Shift+T（Cmd+Shift+T）：新标签页 + 新 shell（PLAN §4.26 快捷键表；shell 由 WB1 提供）。 */
  | { kind: "new-tab" }
  /** Ctrl+Shift+G（Cmd+Shift+G）：打开协作图；已开着就跳到那个标签页（用户 2026-12-03）。 */
  | { kind: "open-flow" }
  /** Ctrl+Tab / Ctrl+Shift+Tab：下一个 / 上一个标签页。 */
  | { kind: "cycle-tab"; step: 1 | -1 }
  /** Ctrl+\（Cmd+\）向右、Ctrl+K Ctrl+\ 向下拆一格；新格子里新开一个 shell（PLAN §4.26）。 */
  | { kind: "split-pane"; direction: "right" | "down" }
  /** Ctrl+1…8（macOS Cmd+1…8）：聚焦第 N 格（照 VS Code `workbench.action.focusNthEditorGroup`）。 */
  | { kind: "focus-pane"; index: number }
  /** Ctrl+K Ctrl+←/→/↑/↓（macOS Cmd+K Cmd+方向键）：聚焦那一侧的相邻格（VS Code `focusLeftGroup` 等）。 */
  | { kind: "focus-side"; side: PaneSide }
  /** Ctrl+Alt+←/→/↑/↓（macOS Cmd+Alt）：把聚焦格移到那一侧，与相邻格换位置（VS Code `moveEditorToNextGroup`）。 */
  | { kind: "move-pane"; side: PaneSide };

/** 分屏的四个方向，与 `workspace/model/tree.ts` 的 `Side` 同义（这个目录不 import 别的目录）。 */
export type PaneSide = "left" | "right" | "up" | "down";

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
  /**
   * 焦点在哪：员工搜索框、别的输入控件（含终端的文本框）、可编辑区域、按钮链接之类的控件（Enter 归它自己）、其它。
   */
  target: "search" | "field" | "editable" | "control" | "other";
  /** 有终端在显示：只有这时才拦缩放热键（别的页面上 Ctrl+= 仍是浏览器的整页缩放）。 */
  zoomActive: boolean;
  /** 焦点在左栏员工列表（`#staff`）里：只有这时 Enter 才打开员工（V1 评审 U2：协作图等空白处的 Enter 不算）。 */
  inStaffList: boolean;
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
  if (!ctx.dialogOpen && ctx.paneActive && mod && event.shiftKey && !event.altKey && (event.code === "KeyW" || event.key.toLowerCase() === "w")) {
    return { kind: "close-pane" };
  }
  // 标签页的两个组合键也是在捕获阶段拦下、不发给终端（§4.26「快捷键」）。弹层开着时让给弹层：
  // 弹层里 Ctrl+Tab 不该悄悄换掉下面的标签页。
  if (!ctx.dialogOpen && !event.altKey) {
    // `Ctrl+Tab` 两个平台都是 Ctrl（表上写「同」）：macOS 上 `Cmd+Tab` 被系统的应用切换器拿走，
    // 网页根本收不到，所以这里不能跟 `mod` 走。`Ctrl+Shift+T` 在 macOS 上是 `Cmd+Shift+T`，用 `mod`。
    const ctrl = event.ctrlKey && !event.metaKey;
    if (ctx.paneActive && ctrl && event.key === "Tab") return { kind: "cycle-tab", step: event.shiftKey ? -1 : 1 };
    // 新建标签页不看 `paneActive`：工作区空着时按它也不该让浏览器「重新打开刚关的标签页」（§4.26）。
    if (mod && event.shiftKey && (event.code === "KeyT" || event.key.toLowerCase() === "t")) return { kind: "new-tab" };
    // 协作图同样不看 `paneActive`：工作区空着时也能打开它（终端聚焦时一样拦下，同 Ctrl+Shift+T）。
    if (mod && event.shiftKey && (event.code === "KeyG" || event.key.toLowerCase() === "g")) return { kind: "open-flow" };
  }
  // 分屏与在分屏之间走动，键位照 VS Code 的默认键位（§4.26「快捷键」）：都要有聚焦格才拦，工作区空着时
  // 这些键留给浏览器 / 宿主。`Ctrl+K` 开头的两个命令（向下拆、聚焦左右上下格）在 `chordStep` 里。
  if (!ctx.dialogOpen && ctx.paneActive && !event.shiftKey) {
    // Ctrl+\ 向右拆一格：`workbench.action.splitEditor`。
    if (mod && !event.altKey && (event.code === "Backslash" || event.key === "\\")) return { kind: "split-pane", direction: "right" };
    // Ctrl+1…8 聚焦第 N 格：VS Code 把 Digit1–8 逐个绑到 `focusFirst`…`focusEighthEditorGroup`。
    const index = digitIndex(event);
    if (mod && !event.altKey && index !== null) return { kind: "focus-pane", index };
    // Ctrl+Alt+←/→/↑/↓ 把聚焦格搬到那一侧：`moveEditorToPreviousGroup` / `moveEditorToNextGroup`（Windows/Linux）。
    if (mod && event.altKey) {
      const side = arrowSide(event);
      if (side !== null) return { kind: "move-pane", side };
    }
  }
  const action = zoomAction(event, ctx.mac);
  if (action === null) return null;
  // 终端在显示时缩放的是终端字号（原有行为）；别处缩放整个界面（用户 2026-12-03）。
  return ctx.zoomActive ? { kind: "zoom", action } : { kind: "ui-zoom", action };
}

/** Ctrl+K 之后最多等多久没有第二个键就作废（毫秒）。不能一直吞着 `Ctrl+K`：VS Code 终端里默认
 * （`terminal.integrated.allowChords`）它不去 shell，但那是 VS Code 自己的选择，crew 只借 1 秒。 */
export const CHORD_TIMEOUT_MS = 1000;

/** 组合键前缀。现在只有 `Ctrl+K`（macOS `Cmd+K`），照 VS Code 的 `focusLeftGroup` 等命令。 */
export type ChordPrefix = "k";

/** 组合键的一步：要执行哪个命令、要不要接着等前缀、要不要吞掉这个键。 */
export interface ChordStep {
  /** 整条组合键完成时要跑的命令；等第二个键、或者这个键不是续键时为 null。 */
  command: Command | null;
  /** 下一个前缀：刚按下 `Ctrl+K` 时是 `"k"`，其余情况是 null（等待结束）。 */
  next: ChordPrefix | null;
  /** 吞掉这个键（不让它去终端 / 浏览器）。 */
  swallow: boolean;
}

/**
 * `Ctrl+K` 开头的组合键（照 VS Code）：`Ctrl+K Ctrl+\` 向下拆一格（`splitEditorOrthogonal`），
 * `Ctrl+K Ctrl+←/→/↑/↓` 聚焦那一侧的相邻格（`focusLeftGroup` / `Right` / `Above` / `Below`）。
 * 前缀只在有聚焦格、没开弹层时开始等（`Ctrl+K` 在终端里是 shell 的杀行键，没东西可切时不该吞）。
 * 等待超时由调用方（`useKeyDispatch`）负责：`CHORD_TIMEOUT_MS` 到了就丢掉前缀，已经吞掉的 `Ctrl+K`
 * 不补发（补发会让终端收到一个迟到的杀行）。
 */
export function chordStep(event: KeyLike, ctx: KeyContext, pending: ChordPrefix | null): ChordStep {
  const mod = ctx.mac ? event.metaKey && !event.ctrlKey : event.ctrlKey && !event.metaKey;
  if (pending !== null) {
    // 单独的修饰键按下（`Ctrl+K` 松手后再按 `Ctrl+\` 时会先来一个只有 `Control` 的 keydown）：不结束等待，
    // 否则「先松开 Ctrl 再按下一个键」就永远凑不成组合键。这个键本身照常放行。
    if (isModifierKey(event)) return { command: null, next: pending, swallow: false };
    // Esc 取消组合键并吞掉：放它进去会顺手关掉终端里正在跑的程序（VS Code 同样把 Esc 排除在 chord 之外）。
    if (ctx.dialogOpen || event.key === "Escape" || event.code === "Escape") return { command: null, next: null, swallow: true };
    // 第二个键带不带 Ctrl 都算（用户 2026-12-03：按完 Ctrl+K 会先松开 Ctrl，再单按方向键——
    // 原来只认 Ctrl+方向键，单按的方向键被当成「不是续键」作废、漏给了终端）。Shift / Alt 组合不算。
    const otherModifier = (ctx.mac ? event.ctrlKey : event.metaKey) || event.shiftKey || event.altKey;
    if (!otherModifier) {
      if (event.code === "Backslash" || event.key === "\\") {
        return { command: { kind: "split-pane", direction: "down" }, next: null, swallow: true };
      }
      const side = arrowSide(event);
      if (side !== null) return { command: { kind: "focus-side", side }, next: null, swallow: true };
    }
    // 不是组合键的续键：这次等待作废，第二个键照常走（`Ctrl+K` 已经花掉了，不能再白吞一个）。
    return { command: null, next: null, swallow: false };
  }
  if (ctx.dialogOpen || !ctx.paneActive || !mod || event.shiftKey || event.altKey) {
    return { command: null, next: null, swallow: false };
  }
  if (event.code === "KeyK" || event.key.toLowerCase() === "k") return { command: null, next: "k", swallow: true };
  return { command: null, next: null, swallow: false };
}

/**
 * 只有修饰键自己的 keydown。`key` 与 `code` 都认：Windows 上开着输入法（即使是英文状态）时，Chromium 会把经过
 * 输入法的键报成 `key: "Process"`（keyCode 229），这时只有 `code` 还是物理键（用户 2026-12-03：两步组合键按不出来）。
 */
function isModifierKey(event: Pick<KeyLike, "key" | "code">): boolean {
  return MODIFIER_KEYS.has(event.key) || MODIFIER_CODES.has(event.code);
}

const MODIFIER_KEYS = new Set(["Control", "Meta", "Shift", "Alt", "AltGraph", "OS"]);
const MODIFIER_CODES = new Set([
  "ControlLeft",
  "ControlRight",
  "ShiftLeft",
  "ShiftRight",
  "AltLeft",
  "AltRight",
  "MetaLeft",
  "MetaRight",
  "OSLeft",
  "OSRight",
]);

/** `Digit1`…`Digit8`（VS Code 只绑主键盘这一排；小键盘的 1…8 在终端里常用，不算）。 */
function digitIndex(event: Pick<KeyLike, "key" | "code">): number | null {
  const byCode = /^Digit([1-8])$/.exec(event.code);
  if (byCode !== null) return Number(byCode[1]);
  // 小键盘的 `key` 也是 "1"…"8"，只能看 `code` 排除（`code` 空着时是合成事件，允许按 `key` 认）。
  if (event.code.startsWith("Numpad")) return null;
  const byKey = /^([1-8])$/.exec(event.key);
  return byKey === null ? null : Number(byKey[1]);
}

/**
 * 四个方向键；别的键返回 null。先看 `code`（输入法开着时 `key` 可能是 `"Process"`，见 `isModifierKey`），
 * 再看 `key`（小键盘关着 NumLock 时 `code` 是 `Numpad4` 一类、`key` 才是 `ArrowLeft`）。
 */
function arrowSide(event: Pick<KeyLike, "key" | "code">): PaneSide | null {
  return sideOf(event.code) ?? sideOf(event.key);
}

function sideOf(name: string): PaneSide | null {
  switch (name) {
    case "ArrowLeft":
      return "left";
    case "ArrowRight":
      return "right";
    case "ArrowUp":
      return "up";
    case "ArrowDown":
      return "down";
    default:
      return null;
  }
}

/**
 * 捕获阶段处理一条命令：执行它，再决定吞不吞——看的是「这是不是应用占用的组合键」，不是执行结果。
 * `captureCommand` 只会返回应用自己占用的键，所以处理不了也不能漏给终端：漏了 `Ctrl+Tab` 没有可切的
 * 标签页时，`Tab` 会作为 0x09 发给 shell 触发补全（评审 I2 就是这么漏的）。
 */
export function captureAction(command: Command | null, run: (command: Command) => boolean): boolean {
  if (command === null) return false;
  run(command);
  return true;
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
  // Enter 只在焦点落在左栏员工列表里、又不在控件上时才算（控件上的 Enter 是点它自己；别处的 Enter 不能打开一个
  // 很久以前高亮过的员工，V1 评审 U2）。
  if (event.key === "Enter") {
    if (ctx.target === "other" && ctx.inStaffList) commands.push({ kind: "staff-open" });
    return commands;
  }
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
  return (
    command.kind === "save" ||
    command.kind === "focus-search" ||
    command.kind === "zoom" ||
    command.kind === "ui-zoom" ||
    command.kind === "close-pane" ||
    command.kind === "new-tab" ||
    command.kind === "open-flow" ||
    command.kind === "cycle-tab" ||
    command.kind === "staff-open"
  );
}

/** 滚轮带这个修饰键才算缩放。macOS 触控板的双指捏合也是带 ctrlKey 的滚轮事件，一并当缩放。 */
export function wheelZooms(event: { ctrlKey: boolean; metaKey: boolean }, mac: boolean): boolean {
  return event.ctrlKey || (mac && event.metaKey);
}

/**
 * 标签栏的滚轮：`deltaY`（鼠标竖着滚）与 `deltaX`（触控板横着滑）都让标签栏左右滚，返回像素量；0 = 不接。
 * 参照 VS Code 的标签栏：它用 `ScrollableElement` 且 `vertical: ScrollbarVisibility.Hidden`，竖着滚没有纵向
 * 可滚的量，于是整个落到横向（`src/vs/base/browser/ui/scrollbar/scrollableElement.ts` 的 wheel 处理）。
 * `Ctrl`/`⌘+滚轮` 是缩放（`wheelZooms`，`useKeyDispatch` 管），这里不抢（用户 2026-12-02）。
 */
export function tabStripScroll(
  event: { ctrlKey: boolean; metaKey: boolean; deltaX: number; deltaY: number; deltaMode: number },
  mac: boolean,
): number {
  if (wheelZooms(event, mac)) return 0;
  const px = event.deltaX !== 0 ? event.deltaX : event.deltaY;
  if (!Number.isFinite(px) || px === 0) return 0;
  if (event.deltaMode === 1) return px * WHEEL_LINE_PX;
  if (event.deltaMode === 2) return px * WHEEL_STEP_PX * 3;
  return px;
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
