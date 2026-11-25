// lint 问题弹层（顶栏 `#lint-badge` 打开）。
//
// 列出 `/api/lint` 的全部问题 —— 包括不属于任何员工的文件（`config.toml` 等）；只有落在
// 当前项目可见员工目录里的，才给一个「打开 <名字>」的跳转，否则点进去只会看到一个报错的详情页。
//
// verify-crew 的 lint 旅程靠 `dialog[open] h2` 读标题、按「打开 bob」定位。

import type { Deferred } from "../api/client";
import { useT } from "../i18n/I18nProvider";
import { Modal } from "../shell/Dialog";
import type { LintFinding } from "../api/types";
import { FailureText } from "../widgets/Failure";

export interface LintDialogProps {
  findings: LintFinding[] | null;
  error: Deferred | null;
  /** 当前项目里可见的员工名：决定哪些问题能跳转。 */
  staffNames: string[];
  onOpenStaff: (name: string) => void;
  onClose: () => void;
}

/** `staff/<name>/…` 里的 `<name>`；名字不在 `staffNames` 里时返回 null（跳不过去）。 */
function staffName(path: string, staffNames: string[]): string | null {
  const match = /^staff\/([^/]+)\//.exec(path);
  const name = match?.[1];
  if (name === undefined) return null;
  return staffNames.includes(name) ? name : null;
}

export function LintDialog({ findings, error, staffNames, onOpenStaff, onClose }: LintDialogProps) {
  const t = useT();
  return (
    <Modal
      title={
        error !== null
          ? t("dialogs.lint_error_title")
          : t("dialogs.lint_title", { n: findings?.length ?? 0 })
      }
      wide
      onClose={onClose}
      actions={
        <button type="button" className="btn" onClick={onClose}>
          {error !== null ? t("common.got_it_btn") : t("common.close_btn")}
        </button>
      }
    >
      {error !== null ? (
        <FailureText failure={error} />
      ) : (
        <div className="lint-list">
          <p className="muted">{t("dialogs.lint_lead", { n: findings?.length ?? 0 })}</p>
          {(findings ?? []).map((finding) => {
            const name = staffName(finding.path, staffNames);
            return (
              <div key={`${finding.path}:${finding.message}`} className="finding">
                <div className="lint-head">
                  <span className="mono">{finding.path}</span>
                  {name === null ? null : (
                    <button type="button" className="link" onClick={() => onOpenStaff(name)}>
                      {t("dialogs.lint_open_btn", { name })}
                    </button>
                  )}
                </div>
                <div>{finding.message}</div>
                <div className="hint">
                  {t("common.hint_label")}
                  <span lang="en">{finding.hint}</span>
                </div>
              </div>
            );
          })}
        </div>
      )}
    </Modal>
  );
}
