// 删除员工弹层（员工页右上「删除…」；员工列表的右键菜单也用它）。
//
// `DELETE /api/staff/<name>` 的 body 要 `{confirm: 员工名}`：手工把要删的名字输对，按钮才可用，
// 避免手滑。整个员工目录真删除、不可恢复（DESIGN 第 26 条）；有在岗实例、是最后一个 commander
// 等情形服务端会拒绝，错误照样显示在弹层里。
//
// 提交前先过一遍全局未保存检查（`widgets/dirty`）：别把正在编辑、还没保存的档案丢掉。

import { useState } from "react";
import { explain, type Explained } from "../api/client";
import { api } from "../api/endpoints";
import { Modal } from "../shell/Dialog";
import { useLang, useT } from "../i18n/I18nProvider";
import { useToast } from "../shell/Toast";
import { confirmDiscard } from "../widgets/dirty";

export interface DeleteDialogProps {
  name: string;
  onClose: () => void;
  /** 删除成功，`dir` 是服务端删掉的员工目录（绝对路径）。 */
  onDeleted: (dir: string) => void;
}

export function DeleteDialog({ name, onClose, onDeleted }: DeleteDialogProps) {
  const t = useT();
  const lang = useLang();
  const notify = useToast();
  const [confirm, setConfirm] = useState("");
  const [error, setError] = useState<Explained | null>(null);
  const [pending, setPending] = useState(false);

  const submit = async () => {
    if (confirm.trim() !== name) return;
    // 这个员工有未保存的编辑时先问：删除会把这些改动一起丢掉（别的员工的修改不相干，V1 评审 U1）。
    if (!(await confirmDiscard(name))) return;
    setError(null);
    setPending(true);
    try {
      const { data } = await api.staff.remove(name, confirm.trim());
      notify({ text: t("Deleted staff member {name}", { name: data.name }) });
      onDeleted(data.dir);
    } catch (err) {
      setError(explain(err, t, lang));
      setPending(false);
    }
  };

  return (
    <Modal
      title={t("Delete staff member {name}", { name })}
      onClose={onClose}
      actions={
        <>
          <button type="button" className="btn" onClick={onClose}>
            {t("Cancel")}
          </button>
          <button
            type="button"
            className="btn danger"
            disabled={pending || confirm.trim() !== name}
            onClick={submit}
          >
            {t("Delete")}
          </button>
        </>
      }
    >
      <p>{t("The whole staff directory (profile, memory, log) is deleted and cannot be recovered. Deleting is refused while the staff member has a running instance, or when it is the last commander.")}</p>
      <label className="field">
        <span className="lbl">{t("Type the staff name {name} to confirm", { name })}</span>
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
                {t("Hint: ")}
                <span lang={error.hintLang}>{error.hint}</span>
              </div>
            ) : null}
          </div>
        )}
      </div>
    </Modal>
  );
}
