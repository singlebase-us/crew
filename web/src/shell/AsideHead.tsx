// 左栏顶部：收起按钮 + 应用名（用户 2026-11-30：左栏占满左侧整个高度，像 herdr app 那样；
// 顶栏只盖主区）。高度和顶栏一样，两条下边线连成一条。
//
// 收起按钮和顶栏的展开按钮用同一个 id `#aside-toggle`（verify-crew 的稳定句柄）：左栏展开时只
// 渲染这里的，收起时只渲染顶栏的，页面上始终只有一个。顶栏不引这个文件，反过来也一样。

import { useT } from "../i18n/I18nProvider";

export interface AsideHeadProps {
  onCollapse: () => void;
}

export function AsideHead({ onCollapse }: AsideHeadProps) {
  const t = useT();
  return (
    <div className="aside-head">
      <button
        id="aside-toggle"
        className="icon-btn"
        type="button"
        title={t("Hide the sidebar")}
        aria-label={t("Hide the sidebar")}
        aria-expanded={true}
        aria-controls="aside"
        onClick={onCollapse}
      >
        ▤
      </button>
      <b className="brand">crew</b>
    </div>
  );
}
