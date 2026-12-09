// 分屏之间的拖动条（PLAN §4.26）：拖动改比例、双击回一半、方向键也能改。
//
// 只传原值：一格至少 20 列 × 5 行，那要看容器像素、还要跟终端尺寸一起算，只有 `workspace/model` 的
// `setRatio` 知道（`min` 由视图按容器像素算好传进去，夹取在模型里）。这里夹一次就会和模型打架。
//
// 拖动用指针捕获：移动、松开都只发给拖动条，不会漏给 xterm（它会当成选字）；页面加 `pane-dragging`
// 类，拖动期间不选中文字、光标固定成对应方向。松手时才 `done`，模型这时才写 cookie：拖一下不会写几百次。
//
// 句柄：`.pane-divider[data-dir="r"|"c"]`；外观与左栏拖动条共用 `.sash`（app.css）。

import { type KeyboardEvent, type PointerEvent, useEffect, useRef, useState } from "react";
import { useT } from "../../i18n/I18nProvider";
import { focusForDrag, showKeyboardFocus } from "../../widgets/sashFocus";
import { Hint } from "../../widgets/Tooltip.tsx";
import { dividerRatio, dragRatio, percent } from "./paneChrome.ts";

export interface DividerProps {
  direction: "r" | "c";
  ratio: number;
  /** 拖动中 `done` 为假（只进内存），松手 / 按键为真（模型写 cookie）。传的是没夹的原值。 */
  onRatio(ratio: number, done: boolean): void;
  onReset(): void;
}

export function Divider({ direction, ratio, onRatio, onReset }: DividerProps) {
  const t = useT();
  // 按下时的指针位置、比例和容器长度；没在拖时为 `null`。
  const drag = useRef<{ at: number; ratio: number; extent: number; last: number } | null>(null);
  const [dragging, setDragging] = useState(false);

  // 拖到一半卸载（关闭分屏、换标签页）时把页面上的类和属性摘掉。
  useEffect(
    () => () => {
      document.documentElement.classList.remove("pane-dragging");
      document.documentElement.removeAttribute("data-pane-drag");
    },
    [],
  );

  /** 整块分屏在这条方向上的像素长度：拖动条的父元素就是分屏容器。 */
  const extentOf = (element: HTMLElement): number => {
    const box = element.parentElement?.getBoundingClientRect();
    if (box === undefined) return 0;
    return direction === "r" ? box.width : box.height;
  };

  const onPointerDown = (event: PointerEvent<HTMLDivElement>) => {
    if (event.button !== 0) return;
    // 不让浏览器开始选字，也不让后面的兼容鼠标事件出去。
    event.preventDefault();
    event.currentTarget.setPointerCapture(event.pointerId);
    focusForDrag(event.currentTarget);
    drag.current = {
      at: direction === "r" ? event.clientX : event.clientY,
      ratio,
      extent: extentOf(event.currentTarget),
      last: ratio,
    };
    setDragging(true);
    document.documentElement.classList.add("pane-dragging");
    document.documentElement.setAttribute("data-pane-drag", direction);
  };

  const onPointerMove = (event: PointerEvent<HTMLDivElement>) => {
    const start = drag.current;
    if (start === null) return;
    const at = direction === "r" ? event.clientX : event.clientY;
    const next = dragRatio(start.ratio, at - start.at, start.extent);
    if (next === start.last) return;
    start.last = next;
    onRatio(next, false);
  };

  const finish = (event: PointerEvent<HTMLDivElement>) => {
    const start = drag.current;
    if (start === null) return;
    drag.current = null;
    setDragging(false);
    document.documentElement.classList.remove("pane-dragging");
    document.documentElement.removeAttribute("data-pane-drag");
    if (event.currentTarget.hasPointerCapture(event.pointerId)) {
      event.currentTarget.releasePointerCapture(event.pointerId);
    }
    onRatio(start.last, true);
  };

  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.ctrlKey || event.metaKey || event.altKey) return;
    const next = dividerRatio(direction, event.key, event.shiftKey, ratio);
    if (next === null) return;
    event.preventDefault();
    event.stopPropagation();
    showKeyboardFocus(event.currentTarget);
    onRatio(next, true);
  };

  return (
    <Hint label={t("Drag to resize; double-click restores the even split")} side={direction === "r" ? "right" : "bottom"}>
      <div
        className={dragging ? "pane-divider sash dragging" : "pane-divider sash"}
        data-dir={direction}
        role="separator"
        tabIndex={0}
        aria-orientation={direction === "r" ? "vertical" : "horizontal"}
        aria-label={t(direction === "r" ? "Pane width" : "Pane height")}
        aria-valuenow={percent(ratio)}
        aria-valuemin={10}
        aria-valuemax={90}
        onPointerDown={onPointerDown}
        onPointerMove={onPointerMove}
        onPointerUp={finish}
        onPointerCancel={finish}
        // 指针捕获被别处摘掉时不会再有 pointerup，这里同样收尾，别让 `.dragging` 与 `pane-dragging` 留着。
        onLostPointerCapture={(event) => finish(event)}
        onDoubleClick={onReset}
        onKeyDown={onKeyDown}
      />
    </Hint>
  );
}
