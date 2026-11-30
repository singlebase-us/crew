// 顶栏：只盖主区（左栏占满左侧整个高度，用户 2026-11-30）。搜索、设置页、协作图入口、招聘、
// lint 徽章、快捷键帮助。界面语言和主题只在设置页里改
// （用户 2026-11-29：「亮色暗色和语言的设置按钮不要放在 topbar，收敛到设置里面去」）。
// 这些 id 是 verify-crew 的稳定句柄（PLAN §4.14），改布局不要换掉。
//
// 它只负责主区，不引左栏的组件：左栏收起时左端多一个展开按钮和应用名（左栏展开时这两样在
// `AsideHead` 里），要知道的只有「左栏开没开」。

import { useI18n } from "../i18n/I18nProvider";

export interface TopbarProps {
  /** 左栏是否展开；收起后左端出现展开按钮和应用名。 */
  asideOpen: boolean;
  onShowAside: () => void;
  /** 当前是否在设置页（入口按钮高亮）。 */
  settingsActive: boolean;
  onSettings: () => void;
  search: string;
  onSearch: (value: string) => void;
  onHire: () => void;
  /** 当前是否在协作图页（入口按钮高亮）。 */
  flowActive: boolean;
  onFlow: () => void;
  /** `null` = 没有 lint 问题（徽章不出现）；`"error"` = 读取失败。 */
  lintBadge: number | "error" | null;
  onLint: () => void;
  onHelp: () => void;
}

export function Topbar(props: TopbarProps) {
  const badge = props.lintBadge;
  const { t } = useI18n();
  return (
    <header>
      {props.asideOpen ? null : (
        <>
          <button
            id="aside-toggle"
            className="btn"
            type="button"
            title={t("Show the sidebar")}
            aria-label={t("Show the sidebar")}
            aria-expanded={false}
            aria-controls="aside"
            onClick={props.onShowAside}
          >
            ▥
          </button>
          <b className="brand">crew</b>
        </>
      )}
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
      <div className="right">
        <button
          id="settings"
          className={props.settingsActive ? "btn on" : "btn"}
          type="button"
          title={t("Settings: interface language, theme, terminal, config.toml")}
          aria-current={props.settingsActive ? "page" : undefined}
          onClick={props.onSettings}
        >
          {t("Settings")}
        </button>
        <button
          id="flow-link"
          className={props.flowActive ? "btn on" : "btn"}
          type="button"
          title={t("Team flow: who assigns to whom, who is working")}
          aria-current={props.flowActive ? "page" : undefined}
          onClick={props.onFlow}
        >
          {t("Team flow")}
        </button>
        <button
          id="hire"
          className="btn"
          type="button"
          title={t("Hire a new staff member")}
          onClick={props.onHire}
        >
          {t("＋ Hire")}
        </button>
        {badge === null ? null : (
          <button
            id="lint-badge"
            className="st b"
            type="button"
            title={
              badge === "error"
                ? t("lint check failed, click to see why")
                : t(["{n} lint problem", "{n} lint problems"], { n: badge })
            }
            onClick={props.onLint}
          >
            {badge === "error" ? "lint ?" : `▲ lint ${badge}`}
          </button>
        )}
        <button
          id="help"
          className="btn"
          type="button"
          title={t("Keyboard shortcuts (?)")}
          onClick={props.onHelp}
        >
          ?
        </button>
      </div>
    </header>
  );
}
