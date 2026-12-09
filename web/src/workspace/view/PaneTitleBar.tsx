// 分屏面板的标题栏（PLAN §4.26）：名字 · cwd · 状态图标 · 分屏 / 关闭。标签页里的每个格子都有，包括
// 没有分屏的那一个（用户 2026-11-30）。
//
// 只接收 props：内容把 `PaneTitle` 算好交过来，所以这里不认识终端、shell、页面（arch.test.ts 检查）。
// 关闭按钮的样子由 `title.closes` 决定，写进 `data-closes`（架构评审 A5）。右键 / Shift+F10 只报坐标，
// 菜单项由工作区的视图给（`widgets/ContextMenu`）。
//
// 句柄：`.pane-title[data-pane]`、`.pane-kind`（只在 shell 上）、`button[data-split]`、`button[data-closes]`。
//
// WK5：标题栏本身可以拖（`draggable`），载荷与落点由工作区的视图给；这里只管把事件报上去。

import { type DragEvent, type KeyboardEvent, type MouseEvent, type PointerEvent } from "react";
import { Columns2, Power, Rows2, X } from "lucide-react";
import { useT } from "../../i18n/I18nProvider";
import { useKeyLabel } from "../../keymap/KeymapProvider.tsx";
import { Hint } from "../../widgets/Tooltip.tsx";
import { StatusGlyph } from "../../widgets/statusGlyph.tsx";
import type { PaneTitle } from "../registry.ts";
import { closeAffordance } from "./paneChrome.ts";

export interface PaneTitleBarProps {
  paneId: string;
  title: PaneTitle;
  focused: boolean;
  onFocus(): void;
  onSplit(direction: "right" | "down"): void;
  onClose(): void;
  /** 菜单打开的位置（视口坐标）：鼠标在哪就在哪，键盘打开时放在标题栏的左下角。 */
  onMenu(at: { x: number; y: number }): void;
  /** 开始拖这一格（WK5）：交给工作区往 `dataTransfer` 里放载荷。 */
  onDragStart(event: DragEvent<HTMLDivElement>): void;
  /** 拖完了（成功或取消都来一次）：落点高亮要收掉。 */
  onDragEnd(): void;
}

export function PaneTitleBar({ paneId, title, focused, onFocus, onSplit, onClose, onMenu, onDragStart, onDragEnd }: PaneTitleBarProps) {
  const t = useT();
  const splitRight = useKeyLabel("split_right");
  const splitDown = useKeyLabel("split_down");
  const close = closeAffordance(title.closes);

  // 点标题栏先把这一格变成聚焦格（键盘快捷键看的是聚焦格）。
  const onPointerDown = (event: PointerEvent<HTMLDivElement>) => {
    if (event.button === 0) onFocus();
  };
  const onContextMenu = (event: MouseEvent<HTMLDivElement>) => {
    // 浏览器自己的菜单在应用界面上没有用，换成这一格的菜单。
    event.preventDefault();
    onMenu({ x: event.clientX, y: event.clientY });
  };
  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    // 键盘打开菜单：Shift+F10（Windows / Linux）或菜单键。
    if (!(event.key === "ContextMenu" || (event.shiftKey && event.key === "F10"))) return;
    event.preventDefault();
    const rect = event.currentTarget.getBoundingClientRect();
    onMenu({ x: rect.left, y: rect.bottom });
  };

  return (
    <div
      className={focused ? "pane-title focused" : "pane-title"}
      data-pane={paneId}
      draggable
      onDragStart={onDragStart}
      onDragEnd={onDragEnd}
      onPointerDown={onPointerDown}
      onContextMenu={onContextMenu}
      onKeyDown={onKeyDown}
    >
      {title.shell ? <span className="pane-kind">{t("shell")}</span> : null}
      <span className="pane-name">{title.name}</span>
      {title.cwd === null ? null : (
        <span className="pane-cwd">{title.cwd}</span>
      )}
      {title.status === null ? null : (
        <Hint label={title.status.label}>
          <span className={`st ${title.status.cls}`} role="img" aria-label={title.status.label}>
            <StatusGlyph name={title.status.name} />
          </span>
        </Hint>
      )}
      <span className="pane-acts">
        <Hint label={t("Split right")} keys={splitRight.keys}>
          <button
            type="button"
            className="pane-btn"
            data-split="right"
            aria-label={t("Split right")}
            aria-keyshortcuts={splitRight.aria}
            onClick={() => onSplit("right")}
          >
            <Columns2 size={12} aria-hidden="true" />
          </button>
        </Hint>
        <Hint label={t("Split down")} keys={splitDown.keys}>
          <button
            type="button"
            className="pane-btn"
            data-split="down"
            aria-label={t("Split down")}
            aria-keyshortcuts={splitDown.aria}
            onClick={() => onSplit("down")}
          >
            <Rows2 size={12} aria-hidden="true" />
          </button>
        </Hint>
        <Hint label={t(close.label)}>
          <button
            type="button"
            className="pane-btn pane-close"
            data-closes={title.closes}
            aria-label={t(close.label)}
            onClick={onClose}
          >
            {close.icon === "power" ? <Power size={12} aria-hidden="true" /> : <X size={12} aria-hidden="true" />}
          </button>
        </Hint>
      </span>
    </div>
  );
}
