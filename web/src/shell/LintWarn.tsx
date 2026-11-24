// 员工详情页顶部的 lint 警告条（`main .lint-warn`，verify-crew 依赖这个选择器）。
//
// lint 只是验证，不占常驻位置：有问题才出现。归属见 PLAN §4.14 的分工表（B 负责）。

import type { LintFinding } from "../api/types";

export function LintWarn({ findings }: { findings: LintFinding[] }) {
  if (findings.length === 0) return null;
  return (
    <div className="lint-warn" aria-label="lint 问题">
      <div className="lint-warn-head">{`▲ 这个员工有 ${findings.length} 个 lint 问题`}</div>
      {findings.map((finding) => (
        <div key={`${finding.path}:${finding.message}`} className="finding">
          <div className="mono">{finding.path}</div>
          <div>{finding.message}</div>
          <div className="hint">{`提示：${finding.hint}`}</div>
        </div>
      ))}
    </div>
  );
}
