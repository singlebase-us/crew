// 设置页的 herdr-core 一节（界面 demo，用户 2026-12-09）：当前版本、装在哪，「检查更新」（没装时是「安装」）
// 打开 `shell/HcInstallDialog.tsx` 的对话框。没有安装器（正式构建，见 `shell/hcInstaller.ts`）时不出现。
// 独立成文件，SettingsPage.tsx 里只挂一行，减少与其它设置项的合并冲突。

import { useT } from "../i18n/I18nProvider";
import { targetName } from "../shell/hcInstall";
import { hcInstaller, useHcSnapshot } from "../shell/hcInstaller";

export function HcSection() {
  const t = useT();
  const installer = hcInstaller();
  const snapshot = useHcSnapshot(installer);
  if (installer === null || snapshot === null) return null;
  const { version, target } = snapshot.installed;
  const where = targetName(target);
  return (
    <section className="setting" id="herdr-core">
      <h2>{t("herdr-core (hc)")}</h2>
      <dl className="hc-facts">
        <dt>{t("Version")}</dt>
        <dd className="mono" id="hc-version">
          {version ?? t("Not installed")}
        </dd>
        <dt>{version === null ? t("Installs to") : t("Installed on")}</dt>
        <dd>{t(where.msg, where.params)}</dd>
      </dl>
      <p className="muted">{t("crew runs every terminal through herdr-core.")}</p>
      <div className="line">
        <button type="button" className="btn" id="hc-check" onClick={installer.check}>
          {version === null ? t("Install…") : t("Check for updates")}
        </button>
      </div>
    </section>
  );
}
