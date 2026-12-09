// 设置、协作图、lint 徽章、快捷键帮助四个按钮（PLAN §4.26）：常驻左栏底部（`AsideFoot`），左栏收起时
// 跟着收起——用户 2026-12-01 定的：收起后顶栏只有展开按钮 + crew + 标签 + 招聘，这几个入口靠展开左栏
// 或快捷键（`?` 开帮助）。视觉稿同日：26px 方形图标，lint 槽位三态是图标 + 文字（勾图标 / 警告图标 + n /
// 警告图标 + `?` 的那三态，见下；图标是 lucide，2026-12-07 起不再写 Unicode 字形），`min-width` 让图标行不会左右跳。
//
// 只有这一份：id 和文案各写一份迟早对不上，`#settings` / `#flow-link` / `#lint-badge` / `#help`
// 这些 verify-crew 句柄因此始终唯一。文字在 `aria-label` 里（按名字点的脚本照样能用），悬停提示用
// `widgets/Tooltip` 的 `Hint`（原生 `title` 在 Windows 上要等一秒，样式也跟不了主题）。

import { Check, CircleQuestionMark, Network, Settings, TriangleExclamationPoint } from "lucide-react";
import { useI18n } from "../i18n/I18nProvider";
import { useKeyLabel } from "../keymap/KeymapProvider.tsx";
import { Hint } from "../widgets/Tooltip.tsx";

export interface NavButtonsProps {
  /** 当前是否在设置页（入口按钮高亮）。 */
  settingsActive: boolean;
  onSettings: () => void;
  /** 当前是否在协作图页（入口按钮高亮）。 */
  flowActive: boolean;
  onFlow: () => void;
  /**
   * lint 徽章：`null` = 还没读到（不出现）；`"ok"` = 没有问题；`"error"` = 读取失败；
   * 数字 = 问题数。
   */
  lintBadge: number | "error" | "ok" | null;
  onLint: () => void;
  onHelp: () => void;
}

export function NavButtons(props: NavButtonsProps) {
  const badge = props.lintBadge;
  const { t } = useI18n();
  const flowKey = useKeyLabel("open_flow");
  const helpKey = useKeyLabel("help");
  const lintTitle =
    badge === "error"
      ? t("lint check failed, click to see why")
      : badge === "ok"
        ? t("No lint problems")
        : typeof badge === "number"
          ? t(["{n} lint problem", "{n} lint problems"], { n: badge })
          : "";
  return (
    <>
      <Hint label={t("Settings: interface language, theme, terminal, config.toml")}>
        <button
          id="settings"
          className={props.settingsActive ? "icon-btn on" : "icon-btn"}
          type="button"
          aria-label={t("Settings")}
          aria-current={props.settingsActive ? "page" : undefined}
          onClick={props.onSettings}
        >
          <Settings size={15} aria-hidden="true" />
        </button>
      </Hint>
      <Hint label={t("Team flow: who assigns to whom, who is working")} keys={flowKey.keys}>
        <button
          id="flow-link"
          className={props.flowActive ? "icon-btn on" : "icon-btn"}
          type="button"
          aria-label={t("Team flow")}
          aria-keyshortcuts={flowKey.aria}
          aria-current={props.flowActive ? "page" : undefined}
          onClick={props.onFlow}
        >
          <Network size={15} aria-hidden="true" />
        </button>
      </Hint>
      {badge === null ? null : (
        <Hint label={lintTitle}>
          <button
            id="lint-badge"
            className="icon-btn badge"
            type="button"
            aria-label={lintTitle}
            data-state={badge === "ok" ? "ok" : badge === "error" ? "error" : "problems"}
            onClick={props.onLint}
          >
            <span className={badge === "ok" ? "st d" : "st b"} aria-hidden="true">
              {badge === "ok" ? <Check size={11} /> : <TriangleExclamationPoint size={11} />}
            </span>
            {badge === "ok" ? null : badge === "error" ? "?" : badge}
          </button>
        </Hint>
      )}
      <Hint label={t("Keyboard shortcuts")} keys={helpKey.keys}>
        <button
          id="help"
          className="icon-btn"
          type="button"
          // 名字不带「(?)」：键位由 aria-keyshortcuts 说，提示里另有 <kbd>（评审 P2-3，读屏少念一遍括号）。
          aria-label={t("Keyboard shortcuts")}
          aria-keyshortcuts={helpKey.aria}
          onClick={props.onHelp}
        >
          <CircleQuestionMark size={15} aria-hidden="true" />
        </button>
      </Hint>
    </>
  );
}
