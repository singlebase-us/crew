// 编辑 profile.toml 弹层。第 1 阶段由 fe-dev-2（B）实现。
//
// 用 `PUT /api/staff/<name>` + `If-Match`（详情 GET 的 ETag）；409 时要提示文件被别处改过。
// 稳定句柄：按钮文本 `编辑 profile`（verify-crew 用它打开弹层）。

import { Modal } from "../shell/Dialog";
import type { StaffDetail } from "../api/types";

export function ProfileEditDialog({ detail, onClose }: { detail: StaffDetail; onClose: () => void }) {
  return (
    <Modal
      title={`编辑 ${detail.name} 的 profile.toml`}
      onClose={onClose}
      actions={
        <button type="button" className="btn" onClick={onClose}>
          关闭
        </button>
      }
    >
      <p className="muted">第 1 阶段由 fe-dev-2（B）实现：整份重写 profile.toml，带 If-Match 冲突处理。</p>
    </Modal>
  );
}
