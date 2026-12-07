// 员工详情页顶部的 lint 警告条（`main .lint-warn`，verify-crew 依赖这个选择器）。
//
// lint 只是验证，不占常驻位置：有问题才出现。归属见 PLAN §4.14 的分工表（B 负责）。

import { TriangleExclamationPoint } from "lucide-react";
import type { LintFinding } from "../api/types";
import { useT } from "../i18n/I18nProvider";

export function LintWarn({ findings }: { findings: LintFinding[] }) {
  const t = useT();
  if (findings.length === 0) return null;
  return (
    <div className="lint-warn" aria-label={t("lint problems")}>
      <div className="lint-warn-head">
        <TriangleExclamationPoint size={12} aria-hidden="true" />
        {t(["This staff member has {n} lint problem", "This staff member has {n} lint problems"], { n: findings.length })}
      </div>
      {findings.map((finding) => (
        <div key={`${finding.path}:${finding.message}`} className="finding">
          <div className="mono">{finding.path}</div>
          <div>{finding.message}</div>
          <div className="hint">
            {t("Hint: ")}
            <span lang="en">{finding.hint}</span>
          </div>
        </div>
      ))}
    </div>
  );
}
