// 顶栏里的标签栏（PLAN §4.26「主区上方一行顶栏」）：标签并进顶栏这一行，行宽只是主区的宽度。
//
// 名字由调用方给（`label`）：员工页是 title 加员工名、终端是给人看的名字、协作图和设置是界面文案。
// 视图层不认员工和终端，所以这里只按内容键顺序画标签页，不查名字；「有没有未保存的修改」同样由
// 调用方（`dirty`）回答。
//
// 布局：标签贴顶栏下沿，右端一个关闭按钮，「+」在滚动区之外；挤到 88px 就横向滚动。视觉细节
// （种类字形、未保存圆点、溢出渐隐）在后面的提交里。
//
// 键盘用户不需要额外的 tab 语义：每个标签页是两个普通的 `<button>`（选中、关闭），Tab 键能走到，
// `Ctrl+Tab` 由 `App` 的命令处理。

import { useEffect, useRef } from "react";
import { useT } from "../../i18n/I18nProvider";
import { type Content, sheetContent, type Workspace } from "../model/sheets.ts";

export interface SheetBarProps {
  ws: Workspace;
  /** 标签页上显示的名字（按它的聚焦内容取）。 */
  label: (content: Content) => string;
  /** 这个标签页里有没有未保存的修改（挂在关闭按钮的提示里）。 */
  dirty: (content: Content) => boolean;
  onActivate: (sheetId: string) => void;
  onClose: (sheetId: string) => void;
  /** 新建标签页（WK4 接上新 shell；现在由 `App` 提示）。 */
  onNew: () => void;
}

export function SheetBar({ ws, label, dirty, onActivate, onClose, onNew }: SheetBarProps) {
  const t = useT();
  const strip = useRef<HTMLDivElement | null>(null);
  // 当前标签页始终滚进视野：12 个标签在 1280 窗口里必然溢出。
  useEffect(() => {
    const el = strip.current;
    const tab = el?.querySelector<HTMLElement>(`[data-sheet="${ws.active ?? ""}"]`);
    if (el === null || !tab) return;
    if (tab.offsetLeft < el.scrollLeft || tab.offsetLeft + tab.offsetWidth > el.scrollLeft + el.clientWidth) {
      el.scrollLeft = tab.offsetLeft - 8;
    }
  }, [ws.active]);

  return (
    <>
      <div className="sheet-tabs" ref={strip}>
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
              key={sheet.id}
            >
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
                ×
              </button>
            </div>
          );
        })}
      </div>
      <button
        id="new-tab"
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
