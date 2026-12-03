// 自定义右键菜单（用户 2026-11-30）：左栏的行、协作图的节点，工作区面板的标题栏，以及终端
// （`term/TermPane.tsx`，2026-12-03）都用它。浏览器自己的菜单（返回 / 刷新 / 另存为…）在应用界面上
// 没有用，改成和这一行有关的动作。输入框、编辑器仍保留系统菜单（`shell/nativeMenu.ts` 判断），否则就没有
// 复制粘贴了。
//
// 放在 `widgets/` 而不是 `shell/`：工作区的视图（`workspace/view/`）只许 import `widgets/`，标题栏
// 的菜单也要用它（PLAN §4.26，WK2 阶段 A 架构评审 B2）。它只依赖 react 和 `i18n/`。
//
// 菜单是普通 DOM（不是 `<dialog>`）：它不该抢焦点环、也不该让整个页面变成模态。键盘：打开时
// 焦点落在第一项，↑ / ↓ / Home / End 在项之间走，Enter / Space 执行，Esc 或 Tab 关掉；
// 点外面、滚动、窗口失焦也关。位置先按鼠标点算，再夹进视口（不出界）。

import { type KeyboardEvent, useEffect, useLayoutEffect, useRef, useState } from "react";
import type { Msg } from "../i18n/core";
import { useT } from "../i18n/I18nProvider";

export interface MenuItem {
  /** verify-crew 的稳定句柄：`#ctx-menu [data-id="…"]`。 */
  id: string;
  label: Msg;
  onSelect: () => void;
  disabled?: boolean;
  /** 删除这类不可撤销的动作，用警告色。 */
  danger?: boolean;
}

export interface MenuRequest {
  /** 鼠标位置（视口坐标）；键盘打开时传这一行的左上角。 */
  x: number;
  y: number;
  /** 菜单的无障碍名字，例如「alice 的操作」。 */
  label: Msg;
  items: MenuItem[];
}

export function ContextMenu({ menu, onClose }: { menu: MenuRequest; onClose: () => void }) {
  const t = useT();
  const listRef = useRef<HTMLUListElement>(null);
  const [pos, setPos] = useState({ x: menu.x, y: menu.y });

  // 先量出真实尺寸再定位：菜单多宽多高取决于文案和语言，算不出来就夹进视口。
  useLayoutEffect(() => {
    const list = listRef.current;
    if (list === null) return;
    const rect = list.getBoundingClientRect();
    const x = Math.min(menu.x, window.innerWidth - rect.width - 8);
    const y = Math.min(menu.y, window.innerHeight - rect.height - 8);
    setPos({ x: Math.max(8, x), y: Math.max(8, y) });
    const first = list.querySelector<HTMLElement>('[role="menuitem"]:not([disabled])');
    first?.focus();
  }, [menu]);

  // 点外面、滚动、窗口失焦都关掉：菜单是绝对定位的，页面一滚就错位了。
  useEffect(() => {
    const onPointerDown = (event: PointerEvent) => {
      if (listRef.current?.contains(event.target as Node) === true) return;
      onClose();
    };
    const onBlur = () => onClose();
    document.addEventListener("pointerdown", onPointerDown, true);
    window.addEventListener("scroll", onClose, true);
    window.addEventListener("blur", onBlur);
    return () => {
      document.removeEventListener("pointerdown", onPointerDown, true);
      window.removeEventListener("scroll", onClose, true);
      window.removeEventListener("blur", onBlur);
    };
  }, [onClose]);

  const onKeyDown = (event: KeyboardEvent<HTMLUListElement>) => {
    const items = [...(listRef.current?.querySelectorAll<HTMLElement>('[role="menuitem"]:not([disabled])') ?? [])];
    const at = items.indexOf(document.activeElement as HTMLElement);
    const focus = (index: number) => {
      event.preventDefault();
      items[(index + items.length) % items.length]?.focus();
    };
    switch (event.key) {
      case "Escape":
        event.preventDefault();
        event.stopPropagation();
        onClose();
        return;
      case "ArrowDown":
        focus(at + 1);
        return;
      case "ArrowUp":
        focus(at - 1);
        return;
      case "Home":
        focus(0);
        return;
      case "End":
        focus(items.length - 1);
        return;
      case "Tab":
        // 菜单里没有别的可聚焦元素：Tab 出去就关掉，不把焦点留在看不见的菜单里。
        onClose();
        return;
      default:
        return;
    }
  };

  return (
    <ul
      id="ctx-menu"
      ref={listRef}
      className="ctxmenu"
      role="menu"
      aria-label={t(menu.label)}
      style={{ left: `${pos.x}px`, top: `${pos.y}px` }}
      onKeyDown={onKeyDown}
    >
      {menu.items.map((item) => (
        <li key={item.id} role="none">
          <button
            type="button"
            role="menuitem"
            data-id={item.id}
            className={item.danger === true ? "ctx-item danger" : "ctx-item"}
            disabled={item.disabled === true}
            onClick={() => {
              onClose();
              item.onSelect();
            }}
          >
            {t(item.label)}
          </button>
        </li>
      ))}
    </ul>
  );
}
