// 设置、协作图、lint 徽章、快捷键帮助四个按钮（PLAN §4.26）：常驻左栏底部（`AsideFoot`），左栏收起时
// 跟着收起——用户 2026-12-01 定的：收起后顶栏只有展开按钮 + crew + 标签 + 招聘，这几个入口靠展开左栏
// 或快捷键（`?` 开帮助）。
//
// 只有这一份：id 和文案各写一份迟早对不上，`#settings` / `#flow-link` / `#lint-badge` / `#help`
// 这些 verify-crew 句柄因此始终唯一。文字放在 `title` / `aria-label` 里，按名字点的脚本照样能用。

import { useI18n } from "../i18n/I18nProvider";

export interface NavButtonsProps {
  /** 当前是否在设置页（入口按钮高亮）。 */
  settingsActive: boolean;
  onSettings: () => void;
  /** 当前是否在协作图页（入口按钮高亮）。 */
  flowActive: boolean;
  onFlow: () => void;
  /** lint 徽章：`null` = 还没读到或没有问题（不出现）；`"error"` = 读取失败；数字 = 问题数。 */
  lintBadge: number | "error" | null;
  onLint: () => void;
  onHelp: () => void;
}

export function NavButtons(props: NavButtonsProps) {
  const badge = props.lintBadge;
  const { t } = useI18n();
  const lintTitle =
    badge === "error"
      ? t("lint check failed, click to see why")
      : typeof badge === "number"
        ? t(["{n} lint problem", "{n} lint problems"], { n: badge })
        : "";
  return (
    <>
      <button
        id="settings"
        className={props.settingsActive ? "nav-btn on" : "nav-btn"}
        type="button"
        title={t("Settings: interface language, theme, terminal, config.toml")}
        aria-label={t("Settings")}
        aria-current={props.settingsActive ? "page" : undefined}
        onClick={props.onSettings}
      >
        ⚙
      </button>
      <button
        id="flow-link"
        className={props.flowActive ? "nav-btn on" : "nav-btn"}
        type="button"
        title={t("Team flow: who assigns to whom, who is working")}
        aria-label={t("Team flow")}
        aria-current={props.flowActive ? "page" : undefined}
        onClick={props.onFlow}
      >
        ◇
      </button>
      {badge === null ? null : (
        <button
          id="lint-badge"
          className="nav-btn badge"
          type="button"
          title={lintTitle}
          aria-label={lintTitle}
          onClick={props.onLint}
        >
          <span className="st b" aria-hidden="true">
            ▲ {badge === "error" ? "?" : badge}
          </span>
        </button>
      )}
      <button
        id="help"
        className="nav-btn"
        type="button"
        title={t("Keyboard shortcuts (?)")}
        aria-label={t("Keyboard shortcuts (?)")}
        onClick={props.onHelp}
      >
        ?
      </button>
    </>
  );
}
