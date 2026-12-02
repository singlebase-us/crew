import { useEffect } from "react";
import { focusInRow, notePointerInput } from "./inputModality";

/**
 * 记下「指针按下」这个事实，给 `keys/inputModality.ts` 用；键盘那边由 `useKeyDispatch` 记（应用
 * 快捷键在它的 window 捕获阶段被 `stopPropagation`，别的 keydown 监听收不到，复审 2-4）。
 *
 * 只认主键：右键只开菜单、不换内容，记成「指针」会让下一次键盘更换被当成鼠标触发。
 * 指针捕获阶段（`pointerdown`）不经过 `keys/` 之外的监听，放在这里满足 `web/src/arch.test.ts`
 * 对外部监听的约束。
 */
export function useInputModality(): void {
  useEffect(() => {
    const onPointer = (event: PointerEvent) => {
      if (event.button !== 0) return;
      notePointerInput(focusInRow());
    };
    document.addEventListener("pointerdown", onPointer, true);
    return () => document.removeEventListener("pointerdown", onPointer, true);
  }, []);
}
