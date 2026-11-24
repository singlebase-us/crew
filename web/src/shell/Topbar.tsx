// 顶栏：搜索、Skill、招聘、lint 徽章、快捷键帮助、主题切换。
// 这些 id 是 verify-crew 的稳定句柄（PLAN §4.14），改布局不要换掉。

import type { Theme } from "./theme";

export interface TopbarProps {
  search: string;
  onSearch: (value: string) => void;
  onSkills: () => void;
  /** Skill 页上有可升级的 skill 时亮一个小圆点。 */
  skillsDot: boolean;
  onHire: () => void;
  /** `null` = 没有 lint 问题（徽章不出现）；`"error"` = 读取失败。 */
  lintBadge: number | "error" | null;
  onLint: () => void;
  onHelp: () => void;
  theme: Theme;
  onToggleTheme: () => void;
}

export function Topbar(props: TopbarProps) {
  const badge = props.lintBadge;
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
        <button id="skills" className="btn" type="button" title="安装 crew 自带 skill" onClick={props.onSkills}>
          Skill
          <span id="skills-dot" className="dot" title="有可升级的 skill" hidden={!props.skillsDot}>
            {" "}
            ●
          </span>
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
      </div>
    </header>
  );
}
