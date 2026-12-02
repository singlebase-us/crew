// 员工改名弹层（员工页右上「重命名…」，PLAN §4.28）。
//
// 改的是员工名 `name`（命令、label、路径里用的数据身份），不是 title。`POST /api/staff/<name>/rename`
// 由服务端做全部校验：名字规则、已占用、在岗实例；拒绝时错误照样显示在弹层里。这里只做和服务端
// 一致的名字格式预检，让按钮在名字明显不对时不可用。
//
// 提交前先过这个员工的未保存检查（`widgets/dirty`）：改名后旧名的员工页关掉，未保存的编辑没处可存。

import { useState } from "react";
import { explain, type Explained } from "../api/client";
import { api } from "../api/endpoints";
import type { Renamed } from "../api/types";
import { Modal } from "../shell/Dialog";
import { useLang, useT } from "../i18n/I18nProvider";
import { useToast } from "../shell/Toast";
import { confirmDiscard } from "../widgets/dirty";

/** 与服务端 `StaffName::parse` 同一条规则（PLAN §3.3）。 */
const STAFF_NAME = /^[a-z][a-z0-9_-]{0,15}$/u;

export interface RenameDialogProps {
  name: string;
  onClose: () => void;
  onRenamed: (renamed: Renamed) => void;
}

export function RenameDialog({ name, onClose, onRenamed }: RenameDialogProps) {
  const t = useT();
  const lang = useLang();
  const notify = useToast();
  const [next, setNext] = useState(name);
  const [error, setError] = useState<Explained | null>(null);
  const [pending, setPending] = useState(false);
  const wanted = next.trim();
  const valid = STAFF_NAME.test(wanted) && wanted !== name;

  const submit = async () => {
    if (!valid) return;
    if (!(await confirmDiscard(name))) return;
    setError(null);
    setPending(true);
    try {
      const { data } = await api.staff.rename(name, wanted);
      notify({ text: t("Renamed staff member {from} to {name}", { from: data.from, name: data.name }) });
      for (const warning of data.warnings) notify({ text: warning });
      onRenamed(data);
    } catch (err) {
      setError(explain(err, t, lang));
      setPending(false);
    }
  };

  return (
    <Modal
      title={t("Rename staff member {name}", { name })}
      onClose={onClose}
      actions={
        <>
          <button type="button" className="btn" onClick={onClose}>
            {t("Cancel")}
          </button>
          <button type="button" className="btn primary" disabled={pending || !valid} onClick={submit}>
            {t("Rename")}
          </button>
        </>
      }
    >
      <p>
        {t(
          "Changes the staff name used in commands, labels and paths (not the title). The staff directory moves, and other staff's reviews_to follow. Renaming is refused while the staff member has a running instance.",
        )}
      </p>
      <label className="field">
        <span className="lbl">{t("New staff name")}</span>
        <input
          type="text"
          className="text mono"
          name="new-staff-name"
          spellCheck={false}
          value={next}
          onChange={(event) => setNext(event.target.value)}
          onKeyDown={(event) => {
            if (event.key === "Enter") void submit();
          }}
        />
        <span className="muted">{t("Lowercase letter first, then a-z, 0-9, - and _, at most 16 characters")}</span>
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
