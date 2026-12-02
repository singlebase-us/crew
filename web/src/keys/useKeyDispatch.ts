// 全应用唯一的 keydown / wheel 监听（PLAN §4.26；`web/src/arch.test.ts` 查别处不许挂）。
//
// 改之前每个终端页各挂一份缩放监听：多开 N 个终端，按一次放大 N 级（D1）。现在只有这一份，
// 按键算成命令（`bindings.ts`），交给调用方（`App.tsx`）执行；执行了才按命令决定拦不拦。
//
// 捕获阶段挂在 window 上：比 xterm 的文本框早，拦下后它收不到；`preventDefault` 让 WebView
// （WebView2 / WebKitGTK / Chromium）不做整页缩放。冒泡阶段给应用快捷键，编辑器、弹层先处理。
//
// 捕获阶段的命令一律吞掉，不看 `run` 的返回值：`captureCommand` 只返回应用自己占用的组合键（缩放、
// Ctrl+Shift+W、Ctrl+Tab、Ctrl+Shift+T），处理得了处理不了都不该漏给终端——漏了 `Ctrl+Tab` 会作为
// 0x09 发给 shell 触发补全（评审 I2 就是这种漏法）。

import { useEffect, useRef } from "react";
import { focusInRow, noteKeyInput } from "./inputModality";
import {
  bubbleCommands,
  captureCommand,
  type Command,
  type KeyContext,
  prevents,
  captureAction,
  wheelZoom,
  wheelZooms,
} from "./bindings";

export interface KeyDispatch {
  /** 有终端在显示：缩放热键与 Ctrl+滚轮只在这时拦下（滚轮监听也只在这时挂，免得别的页面滚动变慢）。 */
  zoomActive: boolean;
  /** 工作区里有聚焦的格子：Ctrl+Shift+W 只在这时拦。 */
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
    const context = (event: KeyboardEvent): KeyContext => ({
      mac,
      dialogOpen: document.querySelector("dialog[open]") !== null,
      target: targetKind(event.target, latest.current.searchId),
      inStaffList: event.target instanceof Element && event.target.closest("#staff") !== null,
      zoomActive: latest.current.zoomActive,
      paneActive: latest.current.paneActive,
    });
    const onCapture = (event: KeyboardEvent) => {
      // 这次交互是键盘（`keys/inputModality.ts`）：应用快捷键在这里就被吞掉，别处的 keydown
      // 监听收不到，所以「输入方式」必须在这里记（复审 2-4）。
      noteKeyInput(focusInRow());
      const swallow = captureAction(captureCommand(event, context(event)), (command) => latest.current.run(command));
      if (!swallow) return;
      event.preventDefault();
      event.stopPropagation();
    };
    const onBubble = (event: KeyboardEvent) => {
      for (const command of bubbleCommands(event, context(event))) {
        if (latest.current.run(command) && prevents(command)) event.preventDefault();
      }
    };
    window.addEventListener("keydown", onCapture, true);
    window.addEventListener("keydown", onBubble);
    return () => {
      window.removeEventListener("keydown", onCapture, true);
      window.removeEventListener("keydown", onBubble);
    };
  }, []);

  const zoomActive = dispatch.zoomActive;
  useEffect(() => {
    if (!zoomActive) return;
    const mac = isMac();
    let carry = 0;
    const onWheel = (event: WheelEvent) => {
      if (!wheelZooms(event, mac)) return;
      event.preventDefault();
      event.stopPropagation();
      const step = wheelZoom(carry, event.deltaY, event.deltaMode);
      carry = step.carry;
      if (step.steps === 0) return;
      latest.current.run({ kind: "zoom", action: step.steps > 0 ? "in" : "out" }, Math.abs(step.steps));
    };
    window.addEventListener("wheel", onWheel, { capture: true, passive: false });
    return () => window.removeEventListener("wheel", onWheel, { capture: true });
  }, [zoomActive]);
}
