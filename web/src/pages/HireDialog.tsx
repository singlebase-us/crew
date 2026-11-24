// 招聘弹层（顶栏 `#hire`）。第 1 阶段由 fe-dev-2（B）实现。
//
// 字段名（`.lbl`）必须和 verify-crew 的填表脚本一致：员工名 / agent / 头衔 / scope / projects /
// model / reviews_to / skills / mcp / args。

import { Modal } from "../shell/Dialog";
import type { AgentName } from "../api/types";

export interface HireDialogProps {
  agents: AgentName[];
  onClose: () => void;
}

export function HireDialog({ agents, onClose }: HireDialogProps) {
  return (
    <Modal
      title="招聘新员工"
      onClose={onClose}
      actions={
        <button type="button" className="btn" onClick={onClose}>
          关闭
        </button>
      }
    >
      <p className="muted">
        {`第 1 阶段由 fe-dev-2（B）实现：POST /api/staff，可用 agent 为 ${agents.join("、")}。`}
      </p>
    </Modal>
  );
}
