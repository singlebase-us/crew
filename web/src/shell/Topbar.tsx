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
          placeholder="搜索员工"
          autoComplete="off"
          spellCheck={false}
          aria-label="搜索员工"
          value={props.search}
          onChange={(event) => props.onSearch(event.target.value)}
        />
      </label>
      <div className="right">
        <button
          id="flow-link"
          className={props.flowActive ? "btn on" : "btn"}
          type="button"
          title="协作图：谁派给谁、谁在干活"
          aria-current={props.flowActive ? "page" : undefined}
          onClick={props.onFlow}
        >
          协作图
        </button>
        <button id="hire" className="btn" type="button" title="招聘新员工" onClick={props.onHire}>
          ＋ 招聘
        </button>
        {badge === null ? null : (
          <button
            id="lint-badge"
            className="st b"
            type="button"
            title={badge === "error" ? "lint 检查失败，点开看原因" : `${badge} 个 lint 问题`}
            onClick={props.onLint}
          >
            {badge === "error" ? "lint ?" : `▲ lint ${badge}`}
          </button>
        )}
        <button id="help" className="btn" type="button" title="快捷键（?）" onClick={props.onHelp}>
          ?
        </button>
        <button id="theme" className="btn" type="button" title="切换亮色 / 暗色" onClick={props.onToggleTheme}>
          {props.theme === "light" ? "☾ 暗色" : "☀ 亮色"}
        </button>
        <button
          id="lang"
          className="btn"
          type="button"
          lang={lang === "zh-CN" ? "en" : "zh-CN"}
          title={t("shell.lang_switch_title")}
          onClick={() => setLang(lang === "zh-CN" ? "en" : "zh-CN")}
        >
          {t("shell.lang_switch_btn")}
        </button>
      </div>
    </header>
  );
}
