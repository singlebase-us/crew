// 终端自己的右键菜单（用户 2026-12-03：右键终端弹出来的是浏览器的「返回 / 刷新 / 检查」）。
// 和左栏行、标签页、面板标题栏用同一个组件（`widgets/ContextMenu.tsx`），项在这里算成纯数据，
// `web-test` 直接测；`term/TermPane.tsx` 把动作接到终端句柄与剪贴板上。
//
// 菜单里只有终端自己就能做的事：复制（有选区才可用）、粘贴、全选、清屏。「向右 / 向下分屏」需要
// 新开 shell，那要 `App` 的 `openShell`（发 `POST /api/terminals`）与工作区命令，面板内容拿不到，
// 所以不在这一版里（标题栏右键仍有那两项）。

import type { MenuItem } from "../widgets/ContextMenu";

/** 打开菜单那一刻终端的状态。 */
export interface TermMenuState {
  /** 终端里有选区：没有选区时「复制」不可用。 */
  hasSelection: boolean;
}

/** 菜单项能做的事（`term/TermPane.tsx` 接到句柄与剪贴板上）。 */
export interface TermMenuActions {
  copy(): void;
  paste(): void;
  selectAll(): void;
  clear(): void;
}

/**
 * 复制、粘贴、全选、清屏（清的是 xterm 的画面与回滚内容，不发给终端里的程序）。
 * 「复制」只跟着选区变，其余三项随时可用：粘贴可以没内容（读不到剪贴板时什么都不做）。
 */
export function termMenuItems(state: TermMenuState, actions: TermMenuActions): MenuItem[] {
  return [
    { id: "copy", label: "Copy", onSelect: actions.copy, disabled: !state.hasSelection },
    { id: "paste", label: "Paste", onSelect: actions.paste },
    { id: "select-all", label: "Select all", onSelect: actions.selectAll },
    { id: "clear", label: "Clear screen", onSelect: actions.clear },
  ];
}
