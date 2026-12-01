// 顶栏里的标签栏（PLAN §4.26「主区上方一行顶栏」）：标签并进顶栏这一行，行宽只是主区的宽度。
//
// 名字由调用方给（`label`）：员工页是 title 加员工名、终端是给人看的名字、协作图和设置是界面文案。
// 视图层不认员工和终端，所以这里只按内容键顺序画标签页，不查名字；「有没有未保存的修改」同样由
// 调用方（`dirty`）回答。
//
// 视觉（视觉稿 2026-12-01，用户拍板）：标签 26px 贴顶栏下沿；左端是种类字形（不靠颜色区分种类，
// 种类不是状态），右端一个槽位——常规是 ×，有未保存修改时是强调色圆点，悬停 / 选中让位给 ×；
// 选中用下沿 2px 强调边。「+」在滚动区之外，挤到 88px 就改横向滚动。
//
// 键盘用户不需要额外的 tab 语义：每个标签页是两个普通的 `<button>`（选中、关闭），Tab 键能走到，
// `Ctrl+Tab` 由 `App` 的命令处理。

import { useCallback, useEffect, useRef, useState } from "react";
import { useT } from "../../i18n/I18nProvider";
import { type Content, sheetContent, type Workspace } from "../model/sheets.ts";

/** 左端种类字形：终端 / 员工页 / 协作图 / 设置。四种形状，不靠颜色。 */
const GLYPH: Record<Content["kind"], string> = { term: "❯", staff: "❏", flow: "◇", settings: "⚙" };

export interface SheetBarProps {
  ws: Workspace;
  /** 标签页上显示的名字（按它的聚焦内容取）。 */
  label: (content: Content) => string;
  /** 这个标签页里有没有未保存的修改（右端槽位显示圆点）。 */
  dirty: (content: Content) => boolean;
  onActivate: (sheetId: string) => void;
  onClose: (sheetId: string) => void;
  /** 新建标签页（WK4 接上新 shell；现在由 `App` 提示）。 */
  onNew: () => void;
}

export function SheetBar({ ws, label, dirty, onActivate, onClose, onNew }: SheetBarProps) {
  const t = useT();
  const strip = useRef<HTMLDivElement | null>(null);
  const [overflow, setOverflow] = useState(false);
  const [shifted, setShifted] = useState(false);

  // 溢出与「左边还藏着标签」：两者都用 mask 渐隐表示（`data-over` / `data-shift`）。
  const measure = useCallback(() => {
    const el = strip.current;
    if (el === null) return;
    setOverflow(el.scrollWidth > el.clientWidth + 1);
    setShifted(el.scrollLeft > 0);
  }, []);

  useEffect(() => {
    const el = strip.current;
    if (el === null) return;
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(el);
    return () => observer.disconnect();
  }, [measure, ws.sheets.length]);

  // 当前标签页始终滚进视野：12 个标签在 1280 窗口里必然溢出。
  useEffect(() => {
    const el = strip.current;
    const tab = el?.querySelector<HTMLElement>(`[data-sheet="${ws.active ?? ""}"]`);
    if (el === null || !tab) return;
    if (tab.offsetLeft < el.scrollLeft || tab.offsetLeft + tab.offsetWidth > el.scrollLeft + el.clientWidth) {
      el.scrollLeft = tab.offsetLeft - 8;
      measure();
    }
  }, [ws.active, measure]);

  return (
    <>
      <div
        className="sheet-tabs"
        ref={strip}
        data-over={overflow ? "1" : "0"}
        data-shift={shifted ? "1" : "0"}
        onScroll={measure}
      >
        {ws.sheets.map((sheet) => {
          const content = sheetContent(sheet);
          const name = content === null ? sheet.id : label(content);
          const active = sheet.id === ws.active;
          const edited = content !== null && dirty(content);
          return (
            <div
              className={active ? "sheet-tab on" : "sheet-tab"}
              data-sheet={sheet.id}
              data-active={active ? "1" : "0"}
              data-dirty={edited ? "1" : "0"}
              key={sheet.id}
            >
              <span className="sheet-tab-glyph" aria-hidden="true">
                {content === null ? "" : GLYPH[content.kind]}
              </span>
              <button
                className="sheet-tab-name"
                type="button"
                title={name}
                aria-current={active ? "page" : undefined}
                onClick={() => onActivate(sheet.id)}
              >
                {name}
              </button>
              <button
                className="sheet-tab-close"
                type="button"
                title={edited ? t("Close {name} (unsaved changes)", { name }) : t("Close {name}", { name })}
                aria-label={edited ? t("Close {name} (unsaved changes)", { name }) : t("Close {name}", { name })}
                onClick={() => onClose(sheet.id)}
              >
                <span className="sheet-tab-dot" aria-hidden="true">
                  ●
                </span>
                <span className="sheet-tab-x" aria-hidden="true">
                  ×
                </span>
              </button>
            </div>
          );
        })}
      </div>
      <button
        id="new-tab"
        className="icon-btn"
        type="button"
        title={t("New tab with a shell")}
        aria-label={t("New tab with a shell")}
        onClick={onNew}
      >
        ＋
      </button>
    </>
  );
}
