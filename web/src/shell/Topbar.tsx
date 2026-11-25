// 顶栏：搜索、协作图入口、招聘、lint 徽章、快捷键帮助、主题切换、界面语言切换。
// 这些 id 是 verify-crew 的稳定句柄（PLAN §4.14），改布局不要换掉。

import { useI18n } from "../i18n/I18nProvider";
import type { Theme } from "./theme";

export interface TopbarProps {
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
  theme: Theme;
  onToggleTheme: () => void;
}

export function Topbar(props: TopbarProps) {
  const badge = props.lintBadge;
  const { lang, setLang, t } = useI18n();
  return (
    <header>
      <b>crew</b>
      <label className="search">
        <kbd>/</kbd>
        <input
          id="search"
          type="search"
          placeholder={t("shell.search_placeholder")}
          autoComplete="off"
          spellCheck={false}
          aria-label={t("shell.search_label")}
          value={props.search}
          onChange={(event) => props.onSearch(event.target.value)}
        />
      </label>
      <div className="right">
        <button
          id="flow-link"
          className={props.flowActive ? "btn on" : "btn"}
          type="button"
          title={t("shell.flow_btn_title")}
          aria-current={props.flowActive ? "page" : undefined}
          onClick={props.onFlow}
        >
          {t("shell.flow_btn")}
        </button>
        <button
          id="hire"
          className="btn"
          type="button"
          title={t("shell.hire_btn_title")}
          onClick={props.onHire}
        >
          {t("shell.hire_btn")}
        </button>
        {badge === null ? null : (
          <button
            id="lint-badge"
            className="st b"
            type="button"
            title={
              badge === "error"
                ? t("shell.lint_badge_error_title")
                : t("shell.lint_count_title", { n: badge })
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
          title={t("shell.help_btn_title")}
          onClick={props.onHelp}
        >
          ?
        </button>
        <button
          id="theme"
          className="btn"
          type="button"
          title={t("shell.theme_btn_title")}
          onClick={props.onToggleTheme}
        >
          {props.theme === "light" ? t("shell.theme_to_dark_btn") : t("shell.theme_to_light_btn")}
        </button>
        {/* 按钮上是目标语言的名字（写在目标语言里），所以 lang 只标这一段；title 是当前
            语言的说明，标在整个按钮上会被一起念成目标语言（review-w A2）。 */}
        <button
          id="lang"
          className="btn"
          type="button"
          title={t("shell.lang_switch_title")}
          onClick={() => setLang(lang === "zh-CN" ? "en" : "zh-CN")}
        >
          <span lang={lang === "zh-CN" ? "en" : "zh-CN"}>{t("shell.lang_switch_btn")}</span>
        </button>
      </div>
    </header>
  );
}
