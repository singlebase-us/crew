// 左栏底部（PLAN §4.26）：员工搜索框 `#search` 与设置 / 协作图 / lint / 帮助四个图标按钮。
//
// 用户 2026-11-30 把搜索框从顶栏挪到这里（顶栏的宽度留给标签页），id 不变、`/` 照旧聚焦它；
// 用户 2026-12-01 定：图标行常驻这里，左栏收起时跟着收起，不挪到顶栏（顶栏只留展开按钮、crew、
// 标签、招聘），这些入口靠展开左栏或快捷键。
//
// 搜索框在左栏里，左栏收起时它跟着 `hidden`，所以 `/` 要先展开左栏再聚焦（`App` 负责）。

import { UpdateEntry } from "./UpdateUI";
import { useT } from "../i18n/I18nProvider";
import { NavButtons, type NavButtonsProps } from "./NavButtons";

export interface AsideFootProps extends NavButtonsProps {
  search: string;
  onSearch: (value: string) => void;
}

export function AsideFoot(props: AsideFootProps) {
  const t = useT();
  return (
    <div className="aside-foot">
      <UpdateEntry />
      <label className="search">
        <kbd>/</kbd>
        <input
          id="search"
          type="search"
          placeholder={t("Search staff")}
          autoComplete="off"
          spellCheck={false}
          aria-label={t("Search staff")}
          value={props.search}
          onChange={(event) => props.onSearch(event.target.value)}
        />
      </label>
      <div className="aside-acts">
        <NavButtons
          settingsActive={props.settingsActive}
          onSettings={props.onSettings}
          flowActive={props.flowActive}
          onFlow={props.onFlow}
          lintBadge={props.lintBadge}
          onLint={props.onLint}
          onHelp={props.onHelp}
        />
      </div>
    </div>
  );
}
