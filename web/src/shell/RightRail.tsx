// 右侧侧栏（crew-rs#327，ADR 0011 §3.11）：只有外壳——标题、收起按钮、左缘拖动条、窄窗口时的覆盖形态；
// 里面放什么由 `App` 传进来（现在只有改动）。宽度与开合存界面偏好，规则见 `rail.ts`。
//
// 和左栏对称（用户 2026-12-09）：从窗口顶到底、是 `.app` 网格的第三列，顶栏与标签栏只盖中间。顶部那一行与顶栏
// 同高、同一条下边线；开着时收起按钮与分支按钮（`#rail-branch`）在这里（`#rail-toggle`，收起后在顶栏右端，同左栏的 `#aside-toggle`；
// 分支按钮收起后不在顶栏，crew-rs#435），
// 桌面 app 的窗口按钮也跟到这里（窗口右上角此时是侧栏）。
//
// 拖动条照左栏（`AsideHandle`）：指针捕获、拖动期间页面加 `aside-dragging`（同一套「不选字、光标不变」）、
// 方向键 ±16（Shift ×4）、Home / End、回车 / 双击复位。

import { GitBranch, PanelRightClose } from "lucide-react";
import { type KeyboardEvent, type PointerEvent, type ReactNode, useCallback, useEffect, useRef, useState } from "react";
import { desktop } from "../api/desktop";
import { tauriWindowGlobal } from "../api/ipc";
import { useT } from "../i18n/I18nProvider";
import { readPref, writePref } from "../i18n/prefs";
import { focusForDrag, showKeyboardFocus } from "../widgets/sashFocus";
import { useKeyLabel } from "../keymap/KeymapProvider";
import { Hint } from "../widgets/Tooltip";
import {
  clampRail,
  parseRailWidth,
  RAIL_DEFAULT,
  RAIL_MIN,
  RAIL_OPEN_KEY,
  RAIL_WIDTH_KEY,
  railKeyWidth,
  railMax,
  railOpenAtStart,
} from "./rail";
import { WindowButtons } from "./Topbar";
import { dragRegion } from "./windowButtons";

export interface RailState {
  open: boolean;
  /** 开 / 关，并记住（之后不再按窗口宽度猜）。 */
  setOpen(open: boolean): void;
  /** 已按当前视口夹好的宽度。 */
  width: number;
  setWidth(width: number, save: boolean): void;
}

export function useRail(): RailState {
  const [open, setOpenState] = useState(() => railOpenAtStart(readPref(RAIL_OPEN_KEY)));
  const [stored, setStored] = useState(() => parseRailWidth(readPref(RAIL_WIDTH_KEY)));
  const [viewport, setViewport] = useState(() => window.innerWidth);
  useEffect(() => {
    const onResize = () => setViewport(window.innerWidth);
    window.addEventListener("resize", onResize);
    return () => window.removeEventListener("resize", onResize);
  }, []);
  const setOpen = useCallback((next: boolean) => {
    setOpenState(next);
    writePref(RAIL_OPEN_KEY, next ? "1" : "0");
  }, []);
  const setWidth = useCallback((width: number, save: boolean) => {
    const next = clampRail(width, window.innerWidth);
    setStored(next);
    if (save) writePref(RAIL_WIDTH_KEY, String(next));
  }, []);
  return { open, setOpen, width: clampRail(stored, viewport), setWidth };
}

export interface RightRailProps {
  title: string;
  /**
   * 右栏正跟着的那个 agent（`shell/rail.ts::railSubject`）：名字与它 worktree 的分支。还没选中 agent 时为 `null`，
   * 不画分支按钮。
   */
  branch: { name: string; branch: string | null } | null;
  rail: RailState;
  /** 收起（`App` 负责把焦点交给顶栏上的同名按钮）。 */
  onHide: () => void;
  children: ReactNode;
}

export function RightRail({ title, branch, rail, onHide, children }: RightRailProps) {
  const t = useT();
  const keys = useKeyLabel("toggle_rail");
  const shell = desktop();
  const tauri = tauriWindowGlobal();
  return (
    <>
      {/* 窄窗口（< 900px）时侧栏盖在整个窗口上：点遮罩关掉。宽窗口下遮罩不显示（app.css）。按下时不让焦点先掉到
          body：收起时 `App` 要看焦点是不是在右栏里，好把它交给内容区。 */}
      <div className="rail-scrim" aria-hidden="true" onMouseDown={(event) => event.preventDefault()} onClick={onHide} />
      <aside id="rail" aria-label={title}>
        <RailHandle width={rail.width} onWidth={rail.setWidth} />
        <div className="rail-head" data-tauri-drag-region={dragRegion(shell, tauri)}>
          <span className="rail-title">{title}</span>
          {branch === null ? null : <BranchButton subject={branch} onHide={onHide} />}
          <Hint label={t("Hide the changes panel")} keys={keys.keys}>
            <button
              id="rail-toggle"
              type="button"
              className="icon-btn"
              aria-label={t("Hide the changes panel")}
              aria-controls="rail"
              aria-expanded={true}
              aria-keyshortcuts={keys.aria}
              onClick={onHide}
            >
              <PanelRightClose size={14} aria-hidden="true" />
            </button>
          </Hint>
          <WindowButtons />
        </div>
        <div className="rail-body">{children}</div>
      </aside>
    </>
  );
}

/**
 * 分支按钮（用户 2026-12-09；crew-rs#435 起收进右栏顶部那一行，右栏收起时它跟着收起）：显示右栏正跟着的 agent
 * 的分支名，点它收起右栏——和旁边的收起按钮同一个动作、同一个 `aria-expanded`。名字与动作都在统一的提示（Radix
 * Tooltip，`Hint`）和 `aria-label` 里。鼠标点完焦点交回内容（`asideFocus.ts`）。
 */
function BranchButton({ subject, onHide }: { subject: { name: string; branch: string | null }; onHide: () => void }) {
  const t = useT();
  const keys = useKeyLabel("toggle_rail");
  const label = t("Hide the changes of {name} (branch {branch})", { name: subject.name, branch: subject.branch ?? t("(detached HEAD)") });
  return (
    <Hint label={label} keys={keys.keys}>
      <button
        id="rail-branch"
        type="button"
        className="icon-btn tb-branch"
        aria-label={label}
        aria-expanded={true}
        aria-controls="rail"
        aria-keyshortcuts={keys.aria}
        onClick={onHide}
      >
        <GitBranch size={14} aria-hidden="true" />
        {subject.branch ? <span className="tb-branch-name mono">{subject.branch}</span> : null}
      </button>
    </Hint>
  );
}

function RailHandle({ width, onWidth }: { width: number; onWidth: (width: number, save: boolean) => void }) {
  const t = useT();
  const drag = useRef<{ x: number; width: number; last: number } | null>(null);
  const [dragging, setDragging] = useState(false);
  useEffect(() => () => document.documentElement.classList.remove("aside-dragging"), []);

  const onPointerDown = (event: PointerEvent<HTMLDivElement>) => {
    if (event.button !== 0) return;
    event.preventDefault();
    event.currentTarget.setPointerCapture(event.pointerId);
    focusForDrag(event.currentTarget);
    drag.current = { x: event.clientX, width, last: width };
    setDragging(true);
    document.documentElement.classList.add("aside-dragging");
  };
  const onPointerMove = (event: PointerEvent<HTMLDivElement>) => {
    const start = drag.current;
    if (start === null) return;
    // 拖动条在左缘：往左拖变宽。
    const next = clampRail(start.width - (event.clientX - start.x), window.innerWidth);
    if (next === start.last) return;
    start.last = next;
    onWidth(next, false);
  };
  const finish = (event: PointerEvent<HTMLDivElement>) => {
    const start = drag.current;
    if (start === null) return;
    drag.current = null;
    setDragging(false);
    document.documentElement.classList.remove("aside-dragging");
    if (event.currentTarget.hasPointerCapture(event.pointerId)) event.currentTarget.releasePointerCapture(event.pointerId);
    onWidth(start.last, true);
  };
  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.ctrlKey || event.metaKey || event.altKey) return;
    const next = railKeyWidth(event.key, event.shiftKey, width, window.innerWidth);
    if (next === null) return;
    event.preventDefault();
    event.stopPropagation();
    showKeyboardFocus(event.currentTarget);
    onWidth(next, true);
  };

  return (
    <div
      className={dragging ? "rail-handle sash dragging" : "rail-handle sash"}
      data-dir="r"
      role="separator"
      tabIndex={0}
      aria-orientation="vertical"
      aria-controls="rail"
      aria-label={t("Changes panel width")}
      aria-valuenow={width}
      aria-valuemin={RAIL_MIN}
      aria-valuemax={railMax(window.innerWidth)}
      onPointerDown={onPointerDown}
      onPointerMove={onPointerMove}
      onPointerUp={finish}
      onPointerCancel={finish}
      onLostPointerCapture={(event) => finish(event)}
      onDoubleClick={() => onWidth(RAIL_DEFAULT, true)}
      onKeyDown={onKeyDown}
    />
  );
}
