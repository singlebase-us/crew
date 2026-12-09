// 设置页的 herdr-core 一节（用户 2026-12-09，PLAN §4.37.4）：当前版本、装在哪、serve 说的问题，
// 「检查更新」（没装好时是「安装…」）打开 `shell/HcInstallDialog.tsx` 的对话框，「已是最新」与查询失败就地一行。
// 按钮只在 `installable` 为真时出现。没有安装器（不在 crew app 里，见 `shell/hcInstaller.ts`）时不出现。
// 独立成文件，SettingsPage.tsx 里只挂一行，减少与其它设置项的合并冲突。

import { useEffect } from "react";
import { LoaderCircle } from "lucide-react";
import { useT } from "../i18n/I18nProvider";
import { dirOf, sectionAction, targetName, type HcCheck } from "../shell/hcInstall";
import { hcInstaller, useHcSnapshot } from "../shell/hcInstaller";
import { HcProblemText } from "../shell/HcInstallDialog";

export function HcSection() {
  const t = useT();
  const installer = hcInstaller();
  const snapshot = useHcSnapshot(installer);
  // 打开设置页时重问一次：用户可能在终端里自己装过、更新过。
  useEffect(() => installer?.refresh(), [installer]);
  if (installer === null || snapshot === null) return null;
  const installed = snapshot.installed;
  if (installed === null) {
    return (
      <section className="setting" id="herdr-core">
        <h2>{t("herdr-core (hc)")}</h2>
        {snapshot.loadError === null ? (
          <p className="muted">{t("Reading the herdr-core status…")}</p>
        ) : (
          <HcProblemText problem={snapshot.loadError} />
        )}
      </section>
    );
  }
  const { version, target } = installed;
  const where = targetName(target);
  const action = sectionAction(installed);
  const busy = snapshot.check?.kind === "checking";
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
      {installed.via === "install_dir" && installed.path !== null ? (
        <p className="muted" id="hc-install-dir">
          {t(
            "hc is installed in {dir}, which is not on your PATH. crew finds it there; add the directory to PATH to run hc in your own terminals.",
            { dir: dirOf(installed.path) },
          )}
        </p>
      ) : null}
      {installed.problem === null ? null : <HcProblemText problem={installed.problem} />}
      {action === null ? null : (
        <div className="line">
          <button type="button" className="btn" id="hc-check" onClick={installer.check} disabled={busy}>
            {action === "install" ? t("Install…") : t("Check for updates")}
          </button>
          {snapshot.check?.kind === "error" ? null : <CheckLine check={snapshot.check} />}
        </div>
      )}
      {snapshot.check?.kind === "error" ? <HcProblemText problem={snapshot.check.problem} /> : null}
    </section>
  );
}

/** 「检查更新」的结果，就地一行（U4：不弹 toast）。 */
function CheckLine({ check }: { check: HcCheck }) {
  const t = useT();
  if (check === null) return null;
  switch (check.kind) {
    case "checking":
      return (
        <span className="muted hc-check-line" id="hc-check-line" role="status">
          <LoaderCircle size={14} className="hc-spin" aria-hidden="true" />
          {t("Checking for updates…")}
        </span>
      );
    case "latest":
      return (
        <span className="muted hc-check-line" id="hc-check-line" role="status">
          {t("herdr-core {version} is the latest version.", { version: check.version })}
        </span>
      );
    case "error":
      return null;
  }
}
