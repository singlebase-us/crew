// 设置页的「运行位置」一节（PLAN §4.12）：只在桌面 app 里出现。
// 独立成文件，SettingsPage.tsx 里只挂一行，减少与其它设置项的合并冲突。

import { useI18n } from "../i18n/I18nProvider";
import { currentDesktopShell } from "./desktopShell";
import type { RunLocation } from "./desktopShell";

export function RunLocationSection() {
  const { t } = useI18n();
  const shell = currentDesktopShell();
  // 浏览器直接打开 serve 页面：没有外壳，这一节不出现。
  if (shell === null) return null;
  const name = (loc: RunLocation) => (loc.kind === "wsl" ? t("WSL: {distro}", { distro: loc.distro }) : t("This PC"));
  return (
    <section className="setting" id="run-location">
      <h2>{t("Run location")}</h2>
      <div className="line">
        <span id="run-location-current">{name(shell.location)}</span>
      </div>
      <p className="muted">{t("Switching stops crew serve here and opens the location picker; staff data stays in each system.")}</p>
      <div className="line">
        <button
          type="button"
          className="btn"
          id="run-location-switch"
          // 外壳拦下这次导航、取消它，再打开选择页；页面本身不会离开。
          onClick={() => window.location.assign(shell.switch)}
        >
          {t("Switch location…")}
        </button>
      </div>
    </section>
  );
}
