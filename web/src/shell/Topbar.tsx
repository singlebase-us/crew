// 顶栏：左栏开关、搜索、设置页、协作图入口、招聘、lint 徽章、快捷键帮助。界面语言和主题只在设置页里改
// （用户 2026-11-29：「亮色暗色和语言的设置按钮不要放在 topbar，收敛到设置里面去」）。
// 这些 id 是 verify-crew 的稳定句柄（PLAN §4.14），改布局不要换掉。

import { useI18n } from "../i18n/I18nProvider";

export interface TopbarProps {
  /** 左栏是否展开；折叠后这里留一个恢复按钮。 */
  asideOpen: boolean;
  onToggleAside: () => void;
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
      <button
        id="aside-toggle"
        className="btn"
        type="button"
        title={props.asideOpen ? t("Hide the sidebar") : t("Show the sidebar")}
        aria-expanded={props.asideOpen}
        onClick={props.onToggleAside}
      >
        {props.asideOpen ? "▤" : "▥"}
      </button>
      <b>crew</b>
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
