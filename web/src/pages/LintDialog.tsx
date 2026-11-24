// lint 问题弹层（顶栏 `#lint-badge` 打开）。第 1 阶段由 fe-dev-2（B）实现。
//
// 列出 /api/lint 的全部问题（包括不属于任何员工的文件），能定位到当前项目员工的给一个跳转。

import { Modal } from "../shell/Dialog";
import type { LintFinding } from "../api/types";

export interface LintDialogProps {
  findings: LintFinding[] | null;
  error: string | null;
  onOpenStaff: (name: string) => void;
  onClose: () => void;
}

export function LintDialog({ findings, error, onClose }: LintDialogProps) {
  return (
    <Modal
      title={error ? "lint 读取失败" : `lint 问题 ${findings?.length ?? 0}`}
      wide
      onClose={onClose}
      actions={
        <button type="button" className="btn" onClick={onClose}>
          关闭
        </button>
      }
    >
      {error ? (
        <p>{error}</p>
      ) : (
        <>
          <p className="muted">第 1 阶段由 fe-dev-2（B）实现：逐条列出、能跳转的给链接。</p>
          {(findings ?? []).map((finding) => (
            <div key={`${finding.path}:${finding.message}`} className="finding">
              <div className="mono">{finding.path}</div>
              <div>{finding.message}</div>
              <div className="hint">{`提示：${finding.hint}`}</div>
            </div>
          ))}
        </>
      )}
    </Modal>
  );
}
