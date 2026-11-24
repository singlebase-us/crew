// 归档员工弹层。第 1 阶段由 fe-dev-2（B）实现。
//
// `DELETE /api/staff/<name>` 的 body 要 `{confirm: 员工名}`；有在岗实例时服务端拒绝。
// 稳定句柄：按钮文本 `归档…`。

import { Modal } from "../shell/Dialog";
import type { StaffDetail } from "../api/types";

export function ArchiveDialog({ detail, onClose }: { detail: StaffDetail; onClose: () => void }) {
  return (
    <Modal
      title={`归档员工 ${detail.name}`}
      onClose={onClose}
      actions={
        <button type="button" className="btn" onClick={onClose}>
          关闭
        </button>
      }
    >
      <p className="muted">
        第 1 阶段由 fe-dev-2（B）实现：确认框里完整输入员工名后提交，整个员工目录移到
        <span className="mono"> $CREW_HOME/archive/staff/</span>。
      </p>
    </Modal>
  );
}
