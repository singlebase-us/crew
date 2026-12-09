// 左栏和主区域之间的拖动条（PLAN §4.14）：拖动、方向键改左栏宽度，双击恢复默认，宽度存 cookie。
//
// 拖动时用指针捕获：移动、松开都只发给拖动条，不会漏给 xterm（它会当成选字）；页面加
// `aside-dragging` 类，拖动期间不选中文字。终端跟着面板变时由它自己的 ResizeObserver 排版，
// 那边等面板停下来 80 ms 才发尺寸，所以拖动中不会每个像素都发一次 RESIZE。

import { type KeyboardEvent, type PointerEvent, useCallback, useEffect, useRef, useState } from "react";
import { readPref, writePref } from "../i18n/prefs";
import { useT } from "../i18n/I18nProvider";
import { focusForDrag, showKeyboardFocus } from "../widgets/sashFocus";
import { Hint } from "../widgets/Tooltip.tsx";
import {
  ASIDE_COOKIE,
  ASIDE_DEFAULT,
  ASIDE_MIN,
  clampWidth,
  keyWidth,
  maxWidth,
  parseWidth,
  serializeWidth,
} from "./asideWidth";

function storeWidth(width: number): void {
  writePref(ASIDE_COOKIE, serializeWidth(width));
}

/** 左栏显示宽度（已按当前视口夹好）和改宽度的函数；`save` 为真时写进 cookie。 */
export function useAsideWidth(): [number, (width: number, save: boolean) => void] {
  const [stored, setStored] = useState(() => parseWidth(readPref(ASIDE_COOKIE)));
  const [viewport, setViewport] = useState(() => window.innerWidth);
  useEffect(() => {
    const onResize = () => setViewport(window.innerWidth);
    window.addEventListener("resize", onResize);
    return () => window.removeEventListener("resize", onResize);
  }, []);
  const change = useCallback((width: number, save: boolean) => {
    const next = clampWidth(width, window.innerWidth);
    setStored(next);
    if (save) storeWidth(next);
  }, []);
  return [clampWidth(stored, viewport), change];
}

export interface AsideHandleProps {
  width: number;
  onWidth: (width: number, save: boolean) => void;
}

export function AsideHandle({ width, onWidth }: AsideHandleProps) {
  const t = useT();
  // 按下时的指针位置和宽度；没在拖时为 `null`。
  const drag = useRef<{ x: number; width: number; last: number } | null>(null);
  const [dragging, setDragging] = useState(false);

  // 拖到一半卸载（例如收起左栏）时把页面类摘掉。
  useEffect(() => () => document.documentElement.classList.remove("aside-dragging"), []);

  const onPointerDown = (event: PointerEvent<HTMLDivElement>) => {
    if (event.button !== 0) return;
    // 不让浏览器开始选字，也不让后面的兼容鼠标事件出去。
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
    const next = clampWidth(start.width + event.clientX - start.x, window.innerWidth);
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
    if (event.currentTarget.hasPointerCapture(event.pointerId)) {
      event.currentTarget.releasePointerCapture(event.pointerId);
    }
    onWidth(start.last, true);
  };
  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.ctrlKey || event.metaKey || event.altKey) return;
    const next = keyWidth(event.key, event.shiftKey, width, window.innerWidth);
    if (next === null) return;
    event.preventDefault();
    event.stopPropagation();
    showKeyboardFocus(event.currentTarget);
    onWidth(next, true);
  };

  return (
    <Hint label={t("Drag to resize the sidebar; double-click restores {width} px", { width: ASIDE_DEFAULT })} side="right">
      <div
        className={dragging ? "aside-handle sash dragging" : "aside-handle sash"}
        data-dir="r"
        role="separator"
        tabIndex={0}
        aria-orientation="vertical"
        aria-controls="aside"
        aria-label={t("Sidebar width")}
        aria-valuenow={width}
        aria-valuemin={ASIDE_MIN}
        aria-valuemax={maxWidth(window.innerWidth)}
        onPointerDown={onPointerDown}
        onPointerMove={onPointerMove}
        onPointerUp={finish}
        onPointerCancel={finish}
        // 指针捕获被别处摘掉时不会再有 pointerup，这里同样收尾，别让 `.dragging` 与 `aside-dragging` 留着。
        onLostPointerCapture={(event) => finish(event)}
        onDoubleClick={() => onWidth(ASIDE_DEFAULT, true)}
        onKeyDown={onKeyDown}
      />
    </Hint>
  );
}
