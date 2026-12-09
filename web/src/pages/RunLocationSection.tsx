// 设置页的「WSL 环境」一节（PLAN §4.12）：只在桌面 app 里出现。
// 独立成文件，SettingsPage.tsx 里只挂一行，减少与其它设置项的合并冲突。

import { useI18n } from "../i18n/I18nProvider";
import { desktop, switchLocation, type RunLocation } from "../api/desktop";

export function RunLocationSection() {
  const { t } = useI18n();
  const shell = desktop();
  // 不在桌面 app 里（单测、开发时的浏览器）：没有外壳，这一节不出现。
  if (shell === null) return null;
  // 这一节只讲 WSL：WSL 下就是发行版名，本机时说没有用它。
  const name = (loc: RunLocation) => (loc.kind === "wsl" ? loc.distro : t("Not used (this PC)"));
  return (
    <section className="setting" id="run-location">
      <h2>{t("WSL environment")}</h2>
      <div className="line">
        <span id="run-location-current">{name(shell.location)}</span>
      </div>
      <p className="muted">{t("Switching stops crew serve here and opens the location picker; staff data stays in each system.")}</p>
      <div className="line">
        <button
          type="button"
          className="btn"
          id="run-location-switch"
          // 外壳结束 serve、打开选择页、关掉本窗口（§4.31.1 `switch_location`）。
          onClick={() => void switchLocation().catch((err: unknown) => console.warn("crew: switch_location failed", err))}
        >
          {t("Switch WSL environment…")}
        </button>
      </div>
    </section>
  );
}
