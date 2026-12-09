// 覆盖式滚动条（用户 2026-12-09：左栏选中 / 焦点底色要铺到侧栏右沿）。
//
// 原生滚动条要么占一条槽（Windows / WebView2：出现时把行挤左 10px，常驻预留又让行底色止于槽前），
// 要么是引擎自己的覆盖式（macOS、WebKitGTK）。WebView2 里纯 CSS 做不出覆盖式，所以滚动容器把原生
// 滚动条藏掉（不占宽度，`app.css` 的 `.aside-body`），这里画一条细条跟着滚动。
//
// 细条放在滚动容器里、当最后一个子元素：外层是零高度、`position: sticky; bottom: 0` 的锚点，细条从它
// 往上挂一个视口那么高。放在容器里，滚轮 / 触控板停在细条上时事件照常冒泡到容器、由浏览器滚（含
// 触控板惯性），不用自己转发 wheel；放在容器外（兄弟节点）就滚不动（评审 2026-12-09 P1-1）。锚点零高度，
// 不改内容高度；放最后、用 bottom 而不是第一个、用 top，避开列表里 `:first-child` 一类选择器。
// 滚动本身仍是容器原生的：滚轮、触控板、键盘（PageUp/Down、方向键、焦点移入时的 scrollIntoView）都不经
// 这里；这里只接「拖滑块」和「点轨道翻页」。辅助技术看到的是容器本身的可滚动区域，这条细条 aria-hidden。
//
// 尺寸与位置写成 CSS 变量（CSSOM，不是内联 style 属性，CSP 不受影响），不走 React 状态：滚动时
// 每帧更新，不该让整棵左栏重渲染。

import { type PointerEvent, type ReactNode, type RefObject, useCallback, useEffect, useRef } from "react";
import { dragScrollTop, pageStep, thumbOf } from "./overlayScroll";

export function OverlayScrollbar({ target }: { target: RefObject<HTMLElement | null> }): ReactNode {
  const trackRef = useRef<HTMLDivElement>(null);
  const drag = useRef<{ pointer: number; startY: number; startTop: number } | null>(null);

  const measure = useCallback(() => {
    const el = target.current;
    const track = trackRef.current;
    if (el === null || track === null) return;
    const thumb = thumbOf(el, el.clientHeight);
    if (thumb === null) {
      track.dataset.state = "hidden";
      return;
    }
    track.dataset.state = "visible";
    track.style.setProperty("--ovsb-h", `${el.clientHeight}px`);
    track.style.setProperty("--ovsb-size", `${thumb.size}px`);
    track.style.setProperty("--ovsb-offset", `${thumb.offset}px`);
  }, [target]);

  useEffect(() => {
    const el = target.current;
    const track = trackRef.current;
    if (el === null || track === null) return;
    let frame = 0;
    const schedule = (): void => {
      if (frame !== 0) return;
      frame = requestAnimationFrame(() => {
        frame = 0;
        measure();
      });
    };
    // 内容高度变（展开 / 折叠、增删行）与视口高度变（拖窗口）都要重量：盯容器本身和它的每个直接子元素，
    // 子元素换了再重新盯一遍。
    const sizes = new ResizeObserver(schedule);
    const watchChildren = (): void => {
      sizes.disconnect();
      sizes.observe(el);
      for (const child of Array.from(el.children)) sizes.observe(child);
      schedule();
    };
    const children = new MutationObserver(watchChildren);
    children.observe(el, { childList: true });
    watchChildren();
    el.addEventListener("scroll", schedule, { passive: true });
    // 拖行排序（HTML5 拖放）经过最右这 10px 时，落点要算在行上，不能被轨道接走。要在捕获阶段听：
    // 行的 dragstart / drop 处理（`shell/useRowDrag.ts`）会 stopPropagation，冒泡到不了 document。
    // 拖动源在拖动中被卸载（轮询刷新换掉了那一行）时 dragend 到不了 document，标记会留下；拖放期间
    // 浏览器不派发指针事件，所以下一次 pointerover 一定在拖完之后，用它兜底清掉（评审 P2-2）。
    const dragOn = (): void => {
      track.dataset.dnd = "";
    };
    const dragOff = (): void => {
      if (track.dataset.dnd === undefined) return;
      delete track.dataset.dnd;
    };
    document.addEventListener("dragstart", dragOn, true);
    document.addEventListener("dragend", dragOff, true);
    document.addEventListener("drop", dragOff, true);
    document.addEventListener("pointerover", dragOff, true);
    return () => {
      cancelAnimationFrame(frame);
      sizes.disconnect();
      children.disconnect();
      el.removeEventListener("scroll", schedule);
      document.removeEventListener("dragstart", dragOn, true);
      document.removeEventListener("dragend", dragOff, true);
      document.removeEventListener("drop", dragOff, true);
      document.removeEventListener("pointerover", dragOff, true);
    };
  }, [target, measure]);

  const onPointerDown = useCallback(
    (event: PointerEvent<HTMLDivElement>) => {
      const el = target.current;
      const track = trackRef.current;
      if (el === null || track === null || event.button !== 0) return;
      // 不让按下抢焦点、也不开始选字：焦点留在原来的行或终端上。
      event.preventDefault();
      const thumb = thumbOf(el, el.clientHeight);
      if (thumb === null) return;
      const y = event.clientY - track.getBoundingClientRect().top;
      const step = pageStep(thumb, y, el.clientHeight);
      if (step !== 0) {
        el.scrollBy({ top: step });
        return;
      }
      drag.current = { pointer: event.pointerId, startY: event.clientY, startTop: el.scrollTop };
      track.setPointerCapture(event.pointerId);
      track.dataset.dragging = "";
    },
    [target],
  );

  const onPointerMove = useCallback(
    (event: PointerEvent<HTMLDivElement>) => {
      const el = target.current;
      const d = drag.current;
      if (el === null || d === null || d.pointer !== event.pointerId) return;
      el.scrollTop = dragScrollTop(el, el.clientHeight, d.startTop, event.clientY - d.startY);
    },
    [target],
  );

  const onPointerEnd = useCallback((event: PointerEvent<HTMLDivElement>) => {
    const d = drag.current;
    if (d === null || d.pointer !== event.pointerId) return;
    drag.current = null;
    const track = trackRef.current;
    if (track !== null) delete track.dataset.dragging;
  }, []);

  return (
    <div className="ovsb-anchor">
      <div
        ref={trackRef}
        className="ovsb"
        data-state="hidden"
        aria-hidden="true"
        onPointerDown={onPointerDown}
        onPointerMove={onPointerMove}
        onPointerUp={onPointerEnd}
        onPointerCancel={onPointerEnd}
        onLostPointerCapture={onPointerEnd}
      >
        <div className="ovsb-thumb" />
      </div>
    </div>
  );
}
