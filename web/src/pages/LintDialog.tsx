// lint 问题弹层（顶栏 `#lint-badge` 打开）。
//
// 列出 `/api/lint` 的全部问题 —— 包括不属于任何员工的文件（`config.toml` 等）；只有落在
// 当前项目可见员工目录里的，才给一个「打开 <名字>」的跳转，否则点进去只会看到一个报错的详情页。
//
// verify-crew 的 lint 旅程靠 `dialog[open] h2` 读标题、按「打开 bob」定位。

import { Modal } from "../shell/Dialog";
import type { LintFinding } from "../api/types";

export interface LintDialogProps {
  findings: LintFinding[] | null;
  error: string | null;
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
  return (
    <Modal
      title={error !== null ? "lint 读取失败" : `lint 问题 ${findings?.length ?? 0}`}
      wide
      onClose={onClose}
      actions={
        <button type="button" className="btn" onClick={onClose}>
          {error !== null ? "知道了" : "关闭"}
        </button>
      }
    >
      {error !== null ? (
        <p>{error}</p>
      ) : (
        <div className="lint-list">
          <p className="muted">
            {`共 ${findings?.length ?? 0} 个问题，包括不属于任何员工的文件（如 config.toml）。`}
          </p>
          {(findings ?? []).map((finding) => {
            const name = staffName(finding.path, staffNames);
            return (
              <div key={`${finding.path}:${finding.message}`} className="finding">
                <div className="lint-head">
                  <span className="mono">{finding.path}</span>
                  {name === null ? null : (
                    <button type="button" className="link" onClick={() => onOpenStaff(name)}>
                      {`打开 ${name}`}
                    </button>
                  )}
                </div>
                <div>{finding.message}</div>
                <div className="hint">{`提示：${finding.hint}`}</div>
              </div>
            );
          })}
        </div>
      )}
    </Modal>
  );
}
