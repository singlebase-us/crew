// 主区顶栏（PLAN §4.26）：一行 = 左端（只在左栏收起时出现的展开按钮）、标签栏、`+` 新建、
// 右端的招聘。搜索框与设置 / 协作图 / lint / 帮助都在左栏底部（`AsideFoot`）——用户 2026-12-01 定的：
// 左栏收起时图标行跟着收起，顶栏只剩展开按钮 + 标签 + 招聘（用户 2026-12-01 17:0x：收起后连 crew
// 名字也不要了，标识只留在左栏顶部，展开就看得见）。
//
// 标签栏由 `App` 组装好传进来（`workspace/view/SheetBar`），顶栏只管排位置。
//
// 桌面 app 里这一行同时是窗口标题栏（PLAN §4.12「窗口控制」，2026-12-02 用户拍板）：
// `data-tauri-drag-region` 取 `deep` 让整行（含标签之间的空隙）可拖动、双击最大化，右端多三个
// 窗口按钮。浏览器里没有外壳数据，`windowButtons()` 返回 null，拖动属性与按钮都不出现。

import type { ReactNode } from "react";
import { useT } from "../i18n/I18nProvider";
import { buttonLabels, dragRegion, windowButtons } from "./windowButtons";

export interface TopbarProps {
  asideOpen: boolean;
  onShowAside: () => void;
  /** 标签栏（`workspace/view/SheetBar`），由 `App` 组装好传进来。 */
  tabs: ReactNode;
  onHire: () => void;
}

export function Topbar(props: TopbarProps) {
  const t = useT();
  const shell = (globalThis as { __CREW_DESKTOP__?: unknown }).__CREW_DESKTOP__;
  const tauri = (globalThis as { __TAURI__?: unknown }).__TAURI__;
  const win = windowButtons(shell, tauri);
  const labels = buttonLabels(t);
  return (
    <header
      className={win === null ? undefined : "custom-frame"}
      data-tauri-drag-region={dragRegion(shell, tauri)}
    >
      {props.asideOpen ? null : (
        <div className="tb-left">
          <button
            id="aside-toggle"
            className="icon-btn"
            type="button"
            title={t("Show the sidebar")}
            aria-label={t("Show the sidebar")}
            aria-expanded={false}
            aria-controls="aside"
            onClick={props.onShowAside}
          >
            ▥
          </button>
        </div>
      )}
      {props.tabs}
      <div className="tb-right">
        <button id="hire" className="btn" type="button" onClick={props.onHire}>
          {t("＋ Hire")}
        </button>
      </div>
      {win === null ? null : (
        <div className="win-buttons" role="group" aria-label={t("Window controls")}>
          <button
            className="win-button"
            type="button"
            data-command="minimize"
            title={labels.minimize}
            aria-label={labels.minimize}
            onClick={() => win.minimize()}
          >
            ─
          </button>
          <button
            className="win-button"
            type="button"
            data-command="maximize"
            title={labels.maximize}
            aria-label={labels.maximize}
            onClick={() => win.toggleMaximize()}
          >
            □
          </button>
          <button
            className="win-button"
            type="button"
            data-command="close"
            title={labels.close}
            aria-label={labels.close}
            onClick={() => win.close()}
          >
            ✕
          </button>
        </div>
      )}
    </header>
  );
}
