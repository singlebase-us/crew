// 招聘弹层（顶栏 `#hire`）：`POST /api/staff`，成功后刷新员工与 lint，并选中新员工。
//
// 标题沿用旧网页的「招聘新员工」。字段与文案见 `widgets/StaffForm.tsx`；verify-crew 的
// hire 旅程按 `.lbl` 文本填表，按按钮文本「招聘」提交，读到 toast `已招聘 <name>`。

import { useState } from "react";
import { explain, type Explained } from "../api/client";
import { api } from "../api/endpoints";
import type { AgentName, Meta, StaffSummary } from "../api/types";
import { Modal } from "../shell/Dialog";
import { useLang, useT } from "../i18n/I18nProvider";
import { useToast } from "../shell/Toast";
import { StaffForm } from "../widgets/StaffForm";
import { emptyStaffForm, hireBody, type StaffFormValues } from "../widgets/staffFormValues";
import { titleMissing } from "../widgets/staffTitle";

export interface HireDialogProps {
  agents: AgentName[];
  meta: Meta | null;
  /** 已有员工名，作为 reviews_to 的候选。 */
  staff: StaffSummary[];
  onClose: () => void;
  /** 招聘成功。`available` = 新员工在当前项目可用（scope = project 时可能不可用）。 */
  onHired: (name: string, available: boolean) => void;
}

export function HireDialog({ agents, meta, staff, onClose, onHired }: HireDialogProps) {
  const t = useT();
  const lang = useLang();
  const notify = useToast();
  const [values, setValues] = useState<StaffFormValues>(() => emptyStaffForm(agents[0] ?? "pi"));
  const [error, setError] = useState<Explained | null>(null);
  const [pending, setPending] = useState(false);

  const submit = async () => {
    if (titleMissing(values.title)) {
      setError({ message: t("Title is required"), hint: t("fill in Title, then try again"), hintLang: lang });
      return;
    }
    setError(null);
    setPending(true);
    try {
      const { data } = await api.staff.hire(hireBody(values, lang));
      // 旧网页在这里看刷新后的名单决定要不要选中：scope = project 的员工可能不在本项目里。
      let available = true;
      try {
        const list = await api.staff.list();
        available = list.data.some((entry) => entry.name === data.name);
      } catch {
        // 名单读不到就不猜：仍然上报成功，让 App 决定选中谁。
      }
      notify({
        text: available
          ? t("Hired {name}", { name: data.name })
          : t("Hired {name}, but it is not available in this project (scope = project)", { name: data.name }),
      });
      onHired(data.name, available);
    } catch (err) {
      setError(explain(err, t, lang));
      setPending(false);
    }
  };

  return (
    <Modal
      title={t("Hire a new staff member")}
      onClose={onClose}
      actions={
        <>
          <button type="button" className="btn" onClick={onClose}>
            {t("Cancel")}
          </button>
          <button type="button" className="btn primary" disabled={pending} onClick={submit}>
            {t("Hire")}
          </button>
        </>
      }
    >
      <StaffForm
        hire
        agents={agents}
        names={staff.map((entry) => entry.name)}
        projectRoot={meta?.project.root ?? null}
        value={values}
        onChange={setValues}
        datalistId="hire-staff-names"
      />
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
