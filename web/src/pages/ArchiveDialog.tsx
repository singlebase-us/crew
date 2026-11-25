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
import { useT } from "../i18n/I18nProvider";
import { useToast } from "../shell/Toast";
import { confirmDiscard } from "../widgets/dirty";

export interface ArchiveDialogProps {
  name: string;
  onClose: () => void;
  /** 归档成功，`archived_to` 是服务端给的绝对路径。 */
  onArchived: (archivedTo: string) => void;
}

export function ArchiveDialog({ name, onClose, onArchived }: ArchiveDialogProps) {
  const t = useT();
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
      notify({ text: t("dialogs.archive_done_toast", { path: data.archived_to }) });
      onArchived(data.archived_to);
    } catch (err) {
      const { message, hint } = explain(err, t);
      setError({ message, hint });
      setPending(false);
    }
  };

  return (
    <Modal
      title={t("dialogs.archive_title", { name })}
      onClose={onClose}
      actions={
        <>
          <button type="button" className="btn" onClick={onClose}>
            {t("common.cancel_btn")}
          </button>
          <button
            type="button"
            className="btn danger"
            disabled={pending || confirm.trim() !== name}
            onClick={submit}
          >
            {t("dialogs.archive_confirm_btn")}
          </button>
        </>
      }
    >
      <p>{t("dialogs.archive_lead")}</p>
      <label className="field">
        <span className="lbl">{t("dialogs.archive_confirm_label", { name })}</span>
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
            {error.hint ? (
              <div className="hint">
                {t("common.hint_label")}
                <span lang="en">{error.hint}</span>
              </div>
            ) : null}
          </div>
        )}
      </div>
    </Modal>
  );
}
