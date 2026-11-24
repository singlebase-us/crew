// 归档员工弹层（员工页右上「归档…」）。
//
// `DELETE /api/staff/<name>` 的 body 要 `{confirm: 员工名}`：手工把自己要归档的名字输对，
// 按钮才可用（旧网页如此，避免手滑）。整目录移到 `archive/staff/<name>-<时间戳>`，不删文件；
// 有在岗实例时服务端会拒绝，错误照样显示在弹层里。
//
// 提交前先过一遍全局未保存检查（`widgets/dirty`）：别把正在编辑、还没保存的交接丢掉。

import { useState } from "react";
import { explain } from "../api/client";
import { api } from "../api/endpoints";
import { Modal } from "../shell/Dialog";
import { useToast } from "../shell/Toast";
import { confirmDiscard } from "../widgets/dirty";

export interface ArchiveDialogProps {
  name: string;
  onClose: () => void;
  /** 归档成功，`archived_to` 是服务端给的绝对路径。 */
  onArchived: (archivedTo: string) => void;
}

export function ArchiveDialog({ name, onClose, onArchived }: ArchiveDialogProps) {
  const notify = useToast();
  const [confirm, setConfirm] = useState("");
  const [error, setError] = useState<{ message: string; hint: string } | null>(null);
  const [pending, setPending] = useState(false);

  const submit = async () => {
    if (confirm.trim() !== name) return;
    // 有未保存的编辑时先问：归档会把这些改动一起移走。
    if (!(await confirmDiscard())) return;
    setError(null);
    setPending(true);
    try {
      const { data } = await api.staff.archive(name, confirm.trim());
      notify({ text: `已归档到 ${data.archived_to}` });
      onArchived(data.archived_to);
    } catch (err) {
      const { message, hint } = explain(err);
      setError({ message, hint });
      setPending(false);
    }
  };

  return (
    <Modal
      title={`归档员工 ${name}`}
      onClose={onClose}
      actions={
        <>
          <button type="button" className="btn" onClick={onClose}>
            取消
          </button>
          <button
            type="button"
            className="btn danger"
            disabled={pending || confirm.trim() !== name}
            onClick={submit}
          >
            归档
          </button>
        </>
      }
    >
      <p>
        {`整个员工目录（档案、记忆、日志、交接）会移到 $CREW_HOME/archive/staff/，不删除任何文件；之后 crew staff 和 crew lint 不再列出它。有在岗实例时会被拒绝。`}
      </p>
      <label className="field">
        <span className="lbl">{`输入员工名 ${name} 确认`}</span>
        <input
          type="text"
          className="text mono"
          placeholder={name}
          spellCheck={false}
          value={confirm}
          onChange={(event) => setConfirm(event.target.value)}
        />
      </label>
      <div className="dlg-err">
        {error === null ? null : (
          <div className="finding err">
            <div>{error.message}</div>
            {error.hint ? <div className="hint">{`提示：${error.hint}`}</div> : null}
          </div>
        )}
      </div>
    </Modal>
  );
}
