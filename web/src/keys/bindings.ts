// 按键 → 命令（PLAN §4.39）。纯函数：只看事件里的几个字段和调用方给的上下文，不碰 DOM。
//
// 哪个键做什么只在 `keymap/` 的命令表里；这里按键表查（`keymap/resolve.ts` 的 `pick`），不按字面比较键名
// （`web/src/arch.test.ts` 检查，只许 Esc / Enter / 修饰键名 / `Process`）。分两个阶段，和各处监听的阶段一致：
// - 捕获阶段（`captureCommand`）：全局 / 应用 / 格子范围的命令，比 xterm 的文本框早，拦下后它收不到。
//   两步键的前缀与第二步由 `chordStep` 算，`useKeyDispatch` 负责前缀的超时（`CHORD_TIMEOUT_MS`）。
// - 冒泡阶段（`bubbleCommands`）：页面 / 内容范围的命令（保存、`/`、`?`）与 Esc，编辑器、弹层、右键菜单
//   先处理过的（`defaultPrevented`）不抢。
//
// 这个目录只 import `keymap/`（`web/src/arch.test.ts` 检查）：命令是什么意思、谁来执行，由 `App.tsx` 决定。

import { isDialogKey, isModifierOnly, strokeOf } from "../keymap/chord.ts";
import type { Scope } from "../keymap/commands.ts";
import { pick, pickSecond, type Binding, type Keymap } from "../keymap/resolve.ts";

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
  /** 没被别处处理的 Esc：交给当前内容（协作图退出铺满）。 */
  | { kind: "escape" }
  /**
   * `close_tab`：关闭聚焦格子所在的整个标签页（用户 2026-12-04）。固定页不关，员工页先过未保存检查；面板
   * 标题栏的关闭按钮与右键「关闭面板」仍然只关一格（PLAN §4.26）。
   */
  | { kind: "close-tab" }
  /** `new_shell_tab`：新标签页 + 新 shell（shell 由 WB1 提供）。 */
  | { kind: "new-tab" }
  /** `open_flow`：打开协作图；已开着就跳到那个标签页（用户 2026-12-03）。 */
  | { kind: "open-flow" }
  /** `toggle_sidebar`：收起或展开左栏。 */
  | { kind: "toggle-sidebar" }
  /** `toggle_rail`：收起或展开右侧侧栏（改动，crew-rs#327；同 VS Code 的 `toggleAuxiliaryBar`）。 */
  | { kind: "toggle-rail" }
  /** `next_tab` / `previous_tab`：下一个 / 上一个标签页。 */
  | { kind: "cycle-tab"; step: 1 | -1 }
  /** `split_right` / `split_down`：拆一格，新格子里新开一个 shell（PLAN §4.26）。 */
  | { kind: "split-pane"; direction: "right" | "down" }
  /** `focus_pane_N`：聚焦第 N 格（照 VS Code `workbench.action.focusNthEditorGroup`）。 */
  | { kind: "focus-pane"; index: number }
  /** `focus_left` 等：聚焦那一侧的相邻格（VS Code `focusLeftGroup` 等）。 */
  | { kind: "focus-side"; side: PaneSide }
  /** `move_pane_left` 等：把聚焦格移到那一侧，与相邻格换位置（VS Code `moveEditorToNextGroup`）。 */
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
  /** 输入法正在组字：不认任何命令（PLAN §4.39.3）。 */
  isComposing?: boolean;
}

/** 事件发生时的处境，由 `useKeyDispatch` 从 DOM 读出来。 */
export interface KeyContext {
  /** macOS（滚轮缩放认 Cmd）。键位按 `keymap.platform` 认。 */
  mac: boolean;
  /** 有效键表（`keymap/resolve.ts`）。 */
  keymap: Keymap;
  /** 有弹层开着：应用快捷键全让给弹层。 */
  dialogOpen: boolean;
  /**
   * 焦点在哪：员工搜索框、别的输入控件（含终端的文本框）、可编辑区域、按钮链接之类的控件（Enter 归它自己）、其它。
   */
  target: "search" | "field" | "editable" | "control" | "other";
  /** 有终端在显示：缩放键缩放终端字号，否则缩放整个界面。 */
  zoomActive: boolean;
  /** 工作区里有聚焦的格子：格子范围的命令只在这时跑。 */
  paneActive: boolean;
  /** 设置页的录制框登记了、并且焦点在它上面（`keymap/recording.ts`）：键交给录制框，不跑命令。 */
  recording?: boolean;
}

/**
 * 录制框收不收这个键：录制中，除不带修饰键的 Esc / Tab / Enter（带不带 Shift）外一律收，只按修饰键也收
 * （显示正按着的修饰键）。那三个键照常走给对话框（PLAN §4.39.6）。
 */
export function recordingTakes(event: KeyLike, ctx: KeyContext): boolean {
  if (ctx.recording !== true) return false;
  // 组字中 `strokeOf` 没有候选；这里只问「是不是那三个键」，所以按不在组字认（不展开事件：DOM 事件的字段在原型上）。
  const { key, code, ctrlKey, metaKey, altKey, shiftKey } = event;
  return !strokeOf({ key, code, ctrlKey, metaKey, altKey, shiftKey }).some(isDialogKey);
}

/**
 * 命令的作用范围此刻成不成立（PLAN §4.39.2）。设置页的共用说明用 `keymap/resolve.ts` 的同名函数按处境算，
 * 两份由 `bindings.test.ts` 在五种处境下比对（KB2 评审 P2-3）。
 */
export function scopeApplies(scope: Scope, event: KeyLike, ctx: KeyContext): boolean {
  switch (scope) {
    case "global":
      return true;
    case "app":
      return !ctx.dialogOpen;
    case "pane":
      return !ctx.dialogOpen && ctx.paneActive;
    case "page":
      return !ctx.dialogOpen && !event.defaultPrevented && (ctx.target === "other" || ctx.target === "control");
    case "content":
      return !ctx.dialogOpen && !event.defaultPrevented;
  }
}

function applies(event: KeyLike, ctx: KeyContext): (binding: Binding) => boolean {
  return (binding) => scopeApplies(binding.scope, event, ctx);
}

const SIDE_IDS: Readonly<Record<string, PaneSide>> = { left: "left", right: "right", up: "up", down: "down" };

/** 命令 id → 要执行的命令。 */
function commandOf(id: string, ctx: KeyContext): Command | null {
  switch (id) {
    case "new_shell_tab":
      return { kind: "new-tab" };
    case "open_flow":
      return { kind: "open-flow" };
    case "toggle_sidebar":
      return { kind: "toggle-sidebar" };
    case "toggle_rail":
      return { kind: "toggle-rail" };
    case "next_tab":
      return { kind: "cycle-tab", step: 1 };
    case "previous_tab":
      return { kind: "cycle-tab", step: -1 };
    case "close_tab":
      return { kind: "close-tab" };
    case "split_right":
      return { kind: "split-pane", direction: "right" };
    case "split_down":
      return { kind: "split-pane", direction: "down" };
    case "zoom_in":
    case "zoom_out":
    case "zoom_reset": {
      const action: ZoomAction = id === "zoom_in" ? "in" : id === "zoom_out" ? "out" : "reset";
      // 终端在显示时缩放的是终端字号；别处缩放整个界面（用户 2026-12-03）。
      return ctx.zoomActive ? { kind: "zoom", action } : { kind: "ui-zoom", action };
    }
    case "save":
      return { kind: "save" };
    case "focus_search":
      return { kind: "focus-search" };
    case "help":
      return { kind: "help" };
  }
  const pane = /^focus_pane_([1-8])$/u.exec(id);
  if (pane !== null) return { kind: "focus-pane", index: Number(pane[1]) };
  const focus = /^focus_(left|right|up|down)$/u.exec(id);
  if (focus !== null) return { kind: "focus-side", side: SIDE_IDS[focus[1] ?? ""] ?? "left" };
  const move = /^move_pane_(left|right|up|down)$/u.exec(id);
  if (move !== null) return { kind: "move-pane", side: SIDE_IDS[move[1] ?? ""] ?? "left" };
  return null;
}

/**
 * 捕获阶段的命令：拦下后不再发给终端，也不让 WebView 做整页缩放 / 关标签页。按键表挑出来的那条若属于
 * 冒泡阶段（保存、`/`），这里不接，留给 `bubbleCommands`；两步键的前缀由 `chordStep` 接。
 */
export function captureCommand(event: KeyLike, ctx: KeyContext): Command | null {
  if (recordingTakes(event, ctx)) return null;
  const picked = pick(ctx.keymap, strokeOf(event), applies(event, ctx));
  if (picked === null || picked.kind !== "run" || picked.binding.phase !== "capture") return null;
  return commandOf(picked.binding.id, ctx);
}

/** 两步键的前缀之后最多等多久没有第二个键就作废（毫秒，PLAN §4.39.2：不开放）。不能一直吞着 `Ctrl+K`：
 * VS Code 终端里默认（`terminal.integrated.allowChords`）它不去 shell，但那是 VS Code 自己的选择，crew 只借 1 秒。 */
export const CHORD_TIMEOUT_MS = 1000;

/** 正在等第二步的前缀：第一步规范形的文字（`keymap/chord.ts` 的 `strokeText`，如 `ctrl+k`）。 */
export type ChordPrefix = string;

/** 组合键的一步：要执行哪个命令、要不要接着等前缀、要不要吞掉这个键。 */
export interface ChordStep {
  /** 整条组合键完成时要跑的命令；等第二个键、或者这个键不是续键时为 null。 */
  command: Command | null;
  /** 下一个前缀：刚按下前缀时是它，其余情况是 null（等待结束）。 */
  next: ChordPrefix | null;
  /** 吞掉这个键（不让它去终端 / 浏览器）。 */
  swallow: boolean;
  /** 交给录制框（`keymap/recording.ts`）：此时 `command` 为 null、`swallow` 为真。 */
  record?: true;
}

/**
 * 两步组合键（默认 `Ctrl+K Ctrl+\` 向下拆、`Ctrl+K Ctrl+方向键` 聚焦相邻格，照 VS Code）。前缀只在至少一条以它
 * 开头的组合键范围成立时开始等（`Ctrl+K` 在终端里是 shell 的杀行键，没东西可切时不该吞），并且要在共用键的
 * 顺序里排第一（PLAN §4.39.5）。等待超时由调用方（`useKeyDispatch`）负责：`CHORD_TIMEOUT_MS` 到了就丢掉前缀，
 * 已经吞掉的前缀不补发（补发会让终端收到一个迟到的杀行）。
 */
export function chordStep(event: KeyLike, ctx: KeyContext, pending: ChordPrefix | null): ChordStep {
  // 录制中：键交给录制框，等着的前缀作废（录制框是弹层，前缀本来也续不上）。
  if (recordingTakes(event, ctx)) return { command: null, next: null, swallow: true, record: true };
  if (pending !== null) {
    // 单独的修饰键按下（前缀松手后再按 `Ctrl+\` 时会先来一个只有 `Control` 的 keydown）：不结束等待，
    // 否则「先松开 Ctrl 再按下一个键」就永远凑不成组合键。这个键本身照常放行。
    if (isModifierOnly(event)) return { command: null, next: pending, swallow: false };
    // Esc 取消组合键并吞掉：放它进去会顺手关掉终端里正在跑的程序（VS Code 同样把 Esc 排除在 chord 之外）。
    if (ctx.dialogOpen || event.key === "Escape" || event.code === "Escape") return { command: null, next: null, swallow: true };
    // 第二个键带不带第一步的修饰键都算（用户 2026-12-03：按完 Ctrl+K 会先松开 Ctrl，再单按方向键），
    // 其余修饰键要一致（`pickSecond` 按规范形比）。
    const binding = pickSecond(ctx.keymap, pending, strokeOf(event), applies(event, ctx));
    if (binding !== null) return { command: commandOf(binding.id, ctx), next: null, swallow: true };
    // 不是组合键的续键：这次等待作废，第二个键照常走（前缀已经花掉了，不能再白吞一个）。
    return { command: null, next: null, swallow: false };
  }
  const picked = pick(ctx.keymap, strokeOf(event), applies(event, ctx));
  if (picked !== null && picked.kind === "wait") return { command: null, next: picked.prefix, swallow: true };
  return { command: null, next: null, swallow: false };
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

/** 冒泡阶段的一条命令，`user` = 来自用户写的键（命令跑了一律 `preventDefault`，PLAN §4.39.5）。 */
export interface BubbleMatch {
  command: Command;
  user: boolean;
}

/** 冒泡阶段的命令，按顺序执行；可能有两条（搜索框里的 Esc 同时也是 `escape`）。 */
export function bubbleMatches(event: KeyLike, ctx: KeyContext): BubbleMatch[] {
  const out: BubbleMatch[] = [];
  if (recordingTakes(event, ctx)) return out;
  // 弹层、编辑器先处理过的 Esc 不抢；弹层开着时 Esc 照旧也交出去（改之前协作图的 Esc 监听不看弹层）。
  if (event.key === "Escape" && !event.defaultPrevented) out.push({ command: { kind: "escape" }, user: false });
  if (ctx.dialogOpen) return out;
  // 搜索框的 Esc / Enter 是固定行（控件自己的键）。
  if (ctx.target === "search" && !event.ctrlKey && !event.metaKey && !event.altKey) {
    if (event.key === "Escape") out.push({ command: { kind: "search-escape" }, user: false });
    else if (event.key === "Enter") out.push({ command: { kind: "search-enter" }, user: false });
  }
  const picked = pick(ctx.keymap, strokeOf(event), applies(event, ctx));
  if (picked !== null && picked.kind === "run" && picked.binding.phase === "bubble") {
    const command = commandOf(picked.binding.id, ctx);
    if (command !== null) out.push({ command, user: picked.binding.user });
  }
  return out;
}

/** 冒泡阶段的命令（不带来源）。 */
export function bubbleCommands(event: KeyLike, ctx: KeyContext): Command[] {
  return bubbleMatches(event, ctx).map((match) => match.command);
}

/** 冒泡阶段的命令跑了以后要不要 `preventDefault`：用户写的键一律拦（`help = "ctrl+p"` 不能顺带弹打印框），默认键看 `prevents`。 */
export function bubblePrevents(match: BubbleMatch): boolean {
  return match.user || prevents(match.command);
}

/**
 * 默认键执行成功之后要不要 `preventDefault`。缩放在捕获阶段另外处理（总是拦）；`/` 不拦的话会把斜杠打进
 * 刚聚焦的搜索框；保存不拦的话浏览器会弹「另存为」。用户写的键一律拦（`bubbleMatches` 的 `user`）。
 */
export function prevents(command: Command): boolean {
  return (
    command.kind === "save" ||
    command.kind === "focus-search" ||
    command.kind === "zoom" ||
    command.kind === "ui-zoom" ||
    command.kind === "close-tab" ||
    command.kind === "new-tab" ||
    command.kind === "open-flow" ||
    command.kind === "cycle-tab"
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
