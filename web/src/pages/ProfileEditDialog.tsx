// 「编辑 profile.toml」弹层（员工页右上「编辑 profile」）。
//
// 整份重写：`PUT /api/staff/<name>` + `If-Match`（详情 GET 的 ETag）。409 说明文件在表单打开
// 之后被 CLI 或 agent 改过 —— 旧网页这时关掉表单，弹一个「文件已被别处修改」，只有一个
// 「重新载入」按钮（不提供覆盖：手写的注释已经被重写掉了，覆盖没有意义）。
//
// 版本号由这个弹层自己 GET 一次拿到，避免用页面里可能已经过期的详情。

import { useCallback, useEffect, useRef, useState } from "react";
import { explain, type Explained, HttpError } from "../api/client";
import { api } from "../api/endpoints";
import type { StaffDetail } from "../api/types";
import { useAsync } from "../hooks";
import { useLang, useT } from "../i18n/I18nProvider";
import { Modal } from "../shell/Dialog";
import { useToast } from "../shell/Toast";
import { FailureText } from "../widgets/Failure";
import { formFromDetail, profileEditBody, StaffForm, type StaffFormValues } from "../widgets/StaffForm";

export interface ProfileEditDialogProps {
  name: string;
  /** 员工名候选（reviews_to 的 datalist）。 */
  staffNames: string[];
  onClose: () => void;
  /** 保存成功或重新载入后：刷新员工、lint 与详情。 */
  onChanged: () => void;
}

export function ProfileEditDialog({ name, staffNames, onClose, onChanged }: ProfileEditDialogProps) {
  const t = useT();
  const lang = useLang();
  const notify = useToast();
  const detail = useAsync<StaffDetail>(
    useCallback(() => api.staff.get(name), [name]),
    `edit:${name}`,
  );
  const [values, setValues] = useState<StaffFormValues | null>(null);
  const [error, setError] = useState<Explained | null>(null);
  const [conflict, setConflict] = useState<Explained | null>(null);
  const [pending, setPending] = useState(false);
  const titleRef = useRef<HTMLInputElement>(null);

  const data = detail.data;
  useEffect(() => {
    if (data !== null) setValues(formFromDetail(data));
  }, [data]);

  // showModal() 在表单加载完之前就执行，焦点会落到「取消」上；旧网页编辑 profile 时
  // 焦点在「头衔」。等表单第一次渲染出来再抢一次焦点 —— values 每次按键都是新对象，
  // 依赖 [values] 会在用户打字时把焦点抢回头衔（N1），所以用 ref 记住只做过一次。
  const focusedRef = useRef(false);
  useEffect(() => {
    if (values === null || focusedRef.current) return;
    focusedRef.current = true;
    titleRef.current?.focus();
  }, [values]);

  const submit = async () => {
    if (values === null || data === null || detail.etag === null) return;
    setError(null);
    setPending(true);
    try {
      await api.staff.edit(name, profileEditBody(values), detail.etag);
      notify({ text: t("profile.toml saved") });
      onChanged();
      onClose();
    } catch (err) {
      const info = explain(err, t, lang);
      if (err instanceof HttpError && err.conflict) {
        setConflict(info);
        setPending(false);
      } else {
        setError(info);
        setPending(false);
      }
    }
  };

  if (conflict !== null) {
    return (
      <Modal
        title={t("Changed elsewhere")}
        onClose={onClose}
        actions={
          <button
            type="button"
            className="btn primary"
            onClick={() => {
              onChanged();
              onClose();
            }}
          >
            {t("Reload")}
          </button>
        }
      >
        <p>{t("profile.toml changed after you opened the form, so this save was not written.")}</p>
        <div className="finding err">
          <div>{conflict.message}</div>
          {conflict.hint ? (
            <div className="hint">
              {t("Hint: ")}
              <span lang={conflict.hintLang}>{conflict.hint}</span>
            </div>
          ) : null}
        </div>
        <p className="muted">{t("Reload, then edit again.")}</p>
      </Modal>
    );
  }

  return (
    <Modal
      title={t("Edit {name}'s profile.toml", { name })}
      onClose={onClose}
      actions={
        <>
          <button type="button" className="btn" onClick={onClose}>
            {t("Cancel")}
          </button>
          <button
            type="button"
            className="btn primary"
            disabled={pending || values === null || detail.etag === null}
            onClick={submit}
          >
            {t("Save")}
          </button>
        </>
      }
    >
      {detail.error !== null ? <FailureText failure={detail.error} /> : null}
      {data === null ? (
        detail.error === null ? <p className="muted">{t("Loading…")}</p> : null
      ) : (
        <>
          <p className="muted">{t("agent = {agent} (cannot be changed). Saving rewrites the whole profile.toml; comments written by hand are not kept.", { agent: data.agent })}</p>
          {values === null ? null : (
            <StaffForm
              hire={false}
              agents={[data.agent]}
              names={staffNames}
              projectRoot={null}
              value={values}
              onChange={setValues}
              titleRef={titleRef}
              datalistId="edit-staff-names"
            />
          )}
        </>
      )}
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
