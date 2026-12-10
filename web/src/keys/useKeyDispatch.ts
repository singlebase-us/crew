// 全应用唯一的 keydown / wheel 监听（PLAN §4.26；`web/src/arch.test.ts` 查别处不许挂）。
//
// 改之前每个终端页各挂一份缩放监听：多开 N 个终端，按一次放大 N 级（D1）。现在只有这一份，
// 按键算成命令（`bindings.ts`），交给调用方（`App.tsx`）执行；执行了才按命令决定拦不拦。
//
// 捕获阶段挂在 window 上：比 xterm 的文本框早，拦下后它收不到；`preventDefault` 让 WebView
// （WebView2 / WebKitGTK / Chromium）不做整页缩放。冒泡阶段给应用快捷键，编辑器、弹层先处理。
//
// 捕获阶段的命令一律吞掉，不看 `run` 的返回值：`captureCommand` 只返回键表里捕获阶段的命令（缩放、
// 关标签页、换标签页、新标签页、拆分屏…，`keymap/commands.ts`），处理得了处理不了都不该漏给终端——漏了
// `Ctrl+Tab` 会作为 0x09 发给 shell 触发补全（评审 I2 就是这种漏法）。两步键的前缀（默认 `Ctrl+K`）要先吞着
// 等第二个键，等不到就按 `CHORD_TIMEOUT_MS` 作废（`chordStep`）。
//
// 应用没接走的宿主行为也在这里拦（`browser.ts`）：整页缩放、刷新、后退、Backspace 后退、文件拖放、
// 拖链接 / 图片。桌面外壳里的 WebView 不会自己「像浏览器」，但网页驱动和 Linux 的 WebKitGTK 仍会。

import { useEffect, useRef } from "react";
import { focusInRow, noteKeyInput } from "./inputModality";
import type { Keymap } from "../keymap/resolve.ts";
import { strokeOf } from "../keymap/chord.ts";
import { recorderFor } from "../keymap/recording.ts";
import {
  bubbleMatches,
  captureCommand,
  type ChordPrefix,
  CHORD_TIMEOUT_MS,
  chordStep,
  type Command,
  type KeyContext,
  bubblePrevents,
  captureAction,
  wheelZoom,
  wheelZooms,
} from "./bindings";
import { bubbleView, captureOutcome, dragsBrowserPayload, isFileDrag } from "./browser";

export interface KeyDispatch {
  /** 有效键表（`App.tsx` 按平台算好，引用不变时不重算）。 */
  keymap: Keymap;
  /** 有终端在显示：缩放键与 Ctrl+滚轮在这时缩放终端字号，其余时候缩放整个界面。 */
  zoomActive: boolean;
  /** 工作区里有聚焦的格子：格子范围的命令（关标签页、分屏…）只在这时跑。 */
  paneActive: boolean;
  /** 员工搜索框的 id：焦点在它上面时 Esc / Enter 另有意思。 */
  searchId: string;
  /** 执行命令；返回是否处理了（没处理的不拦）。`steps` 只给滚轮缩放：一次滚动可能是好几步。 */
  run(command: Command, steps?: number): boolean;
}

function isMac(): boolean {
  return /Mac|iPhone|iPad/.test(navigator.platform);
}

function targetKind(target: EventTarget | null, searchId: string): KeyContext["target"] {
  if (!(target instanceof HTMLElement)) return "other";
  if (target.isContentEditable) return "editable";
  if (target instanceof HTMLInputElement || target instanceof HTMLTextAreaElement || target instanceof HTMLSelectElement) {
    return target.id === searchId ? "search" : "field";
  }
  if (target.closest("button, a[href], [role='button'], [role='tab'], [role='menuitem'], summary") !== null) return "control";
  return "other";
}

export function useKeyDispatch(dispatch: KeyDispatch): void {
  // 监听只挂一次；每次渲染换成最新的执行函数（它闭包着页面状态）。
  const latest = useRef(dispatch);
  latest.current = dispatch;

  useEffect(() => {
    const mac = isMac();
    // 组合键前缀的等待状态：只活在这个 effect 里，`useEffect` 的清理函数顺手清掉定时器。
    let pending: ChordPrefix | null = null;
    let timer: ReturnType<typeof setTimeout> | null = null;
    // 捕获阶段只为拦宿主手势 preventDefault 的事件：冒泡阶段不把它当成别处已处理（`bubbleView`）。
    const hostOnly = new WeakSet<KeyboardEvent>();
    const context = (event: KeyboardEvent): KeyContext => ({
      mac,
      keymap: latest.current.keymap,
      dialogOpen: document.querySelector("dialog[open]") !== null,
      target: targetKind(event.target, latest.current.searchId),
      zoomActive: latest.current.zoomActive,
      paneActive: latest.current.paneActive,
      recording: recorderFor(event.target) !== null,
    });
    const onCapture = (event: KeyboardEvent) => {
      // 这次交互是键盘（`keys/inputModality.ts`）：应用快捷键在这里就被吞掉，别处的 keydown
      // 监听收不到，所以「输入方式」必须在这里记（复审 2-4）。
      noteKeyInput(focusInRow());
      const ctx = context(event);
      // 两步键先算：前缀要吞着等第二个键，所以不能交给 `captureCommand`。
      const step = chordStep(event, ctx, pending);
      if (timer !== null) clearTimeout(timer);
      timer = null;
      pending = step.next;
      if (pending !== null) {
        // 等不到第二个键就把前缀丢掉；已经吞掉的前缀不补发，免得终端收到一个迟到的杀行键。
        timer = setTimeout(() => {
          pending = null;
          timer = null;
        }, CHORD_TIMEOUT_MS);
      }
      if (step.swallow) {
        // 录制框收下这个键（`keymap/recording.ts`）：吞掉，命令、宿主手势都不跑。
        if (step.record === true) recorderFor(event.target)?.take(strokeOf(event), event);
        if (step.command !== null) latest.current.run(step.command);
        event.preventDefault();
        event.stopPropagation();
        return;
      }
      const swallow = captureAction(captureCommand(event, ctx), (command) => latest.current.run(command));
      // 应用命令吞掉；宿主行为（缩放 / 刷新 / 后退 / Backspace 后退）只 preventDefault，事件继续
      // 往终端和编辑器传——它们在同一个 keydown 里要拿到 Ctrl+R、Alt+←、F5。
      switch (captureOutcome(swallow, event, ctx)) {
        case "swallow":
          event.preventDefault();
          event.stopPropagation();
          return;
        case "prevent":
          event.preventDefault();
          hostOnly.add(event);
          return;
        case "pass":
          return;
      }
    };
    const onBubble = (event: KeyboardEvent) => {
      for (const match of bubbleMatches(bubbleView(event, hostOnly.has(event)), context(event))) {
        if (latest.current.run(match.command) && bubblePrevents(match)) event.preventDefault();
      }
    };
    window.addEventListener("keydown", onCapture, true);
    window.addEventListener("keydown", onBubble);
    return () => {
      if (timer !== null) clearTimeout(timer);
      window.removeEventListener("keydown", onCapture, true);
      window.removeEventListener("keydown", onBubble);
    };
  }, []);

  // 滚轮一直挂：Ctrl+滚轮在终端里是终端缩放，别处是界面缩放（应用自己的，不让 WebView 自己整页缩放；macOS 的捏合也带 ctrlKey）。
  // `passive: false` 才能 preventDefault；不按 Ctrl 的滚轮原样放行，滚动不受影响。
  useEffect(() => {
    const mac = isMac();
    let carry = 0;
    const onWheel = (event: WheelEvent) => {
      if (!wheelZooms(event, mac)) return;
      event.preventDefault();
      event.stopPropagation();
      const step = wheelZoom(carry, event.deltaY, event.deltaMode);
      carry = step.carry;
      if (step.steps === 0) return;
      // 终端里缩放终端字号，别处缩放整个界面（同按键）。
      const kind = latest.current.zoomActive ? "zoom" : "ui-zoom";
      latest.current.run({ kind, action: step.steps > 0 ? "in" : "out" }, Math.abs(step.steps));
    };
    window.addEventListener("wheel", onWheel, { capture: true, passive: false });
    return () => window.removeEventListener("wheel", onWheel, { capture: true });
  }, []);

  // 拖放：带文件的拖放会让 WebView 打开文件、离开 crew，拦掉；应用自己的行 / 标签页 / 面板拖放
  // 不带 Files，照常。拖图片 / 链接是浏览器的行为，也不让它开始。
  useEffect(() => {
    const dropped = (event: DragEvent): boolean => isFileDrag(typesOf(event));
    const onDragOver = (event: DragEvent) => {
      if (dropped(event)) event.preventDefault();
    };
    const onDrop = (event: DragEvent) => {
      if (!dropped(event)) return;
      event.preventDefault();
      event.stopPropagation();
    };
    const onDragStart = (event: DragEvent) => {
      if (dragsBrowserPayload(event.target instanceof Element ? event.target : null)) event.preventDefault();
    };
    window.addEventListener("dragover", onDragOver);
    window.addEventListener("drop", onDrop);
    window.addEventListener("dragstart", onDragStart, true);
    return () => {
      window.removeEventListener("dragover", onDragOver);
      window.removeEventListener("drop", onDrop);
      window.removeEventListener("dragstart", onDragStart, true);
    };
  }, []);
}

/** `DataTransfer.types` 是只读列表；拿不到（合成的拖放事件）当没有。 */
function typesOf(event: DragEvent): readonly string[] {
  return event.dataTransfer === null ? [] : Array.from(event.dataTransfer.types);
}
