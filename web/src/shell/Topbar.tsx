// 主区顶栏（PLAN §4.26）：一行 = 左端（只在左栏收起时出现的展开按钮）、标签栏、`+` 新建、
// 右端的招聘。搜索框与设置 / 协作图 / lint / 帮助都在左栏底部（`AsideFoot`）——用户 2026-12-01 定的：
// 左栏收起时图标行跟着收起，顶栏只剩展开按钮 + 标签 + 招聘（用户 2026-12-01 17:0x：收起后连 crew
// 名字也不要了，标识只留在左栏顶部，展开就看得见）。
//
// 标签栏由 `App` 组装好传进来（`workspace/view/SheetBar`），顶栏只管排位置。

import type { ReactNode } from "react";
import { useT } from "../i18n/I18nProvider";

export interface TopbarProps {
  asideOpen: boolean;
  onShowAside: () => void;
  /** 标签栏（`workspace/view/SheetBar`），由 `App` 组装好传进来。 */
  tabs: ReactNode;
  onHire: () => void;
}

export function Topbar(props: TopbarProps) {
  const t = useT();
  return (
    <header>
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
    </header>
  );
}
