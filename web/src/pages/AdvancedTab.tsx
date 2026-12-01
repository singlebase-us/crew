// 「高级」标签：编辑 profile.toml（整份重写）。
//
// 这个面板常驻、用 hidden 切换（见 StaffPage 顶部注释）：切走再切回来，填了一半的表单还在。
// 第一次切到这个标签才 GET 详情拿 ETag，之后重新载入用同一份请求。
//
// `PUT /api/staff/<name>` + `If-Match`。409 说明文件在表单打开之后被 CLI 或 agent 改过：
// 不提供覆盖（手写的注释已经被重写掉了），只给「重新载入」——旧网页的编辑弹层也是这样。

import { useEffect, useRef, useState } from "react";
import { explain, type Explained, HttpError } from "../api/client";
import { api } from "../api/endpoints";
import type { AgentName, StaffDetail } from "../api/types";
import { useAsync } from "../hooks";
import { useLang, useT } from "../i18n/I18nProvider";
import { useToast } from "../shell/Toast";
import { FailureText } from "../widgets/Failure";
import { useDirty } from "../widgets/useDirty";
import { StaffForm } from "../widgets/StaffForm";
import { formFromDetail, profileEditBody, type StaffFormValues } from "../widgets/staffFormValues";
import { titleMissing } from "../widgets/staffTitle";

export interface AdvancedTabProps {
  name: string;
  /** agent 下拉框的选项（`meta.agents`）；员工当前的 agent 不在里面时也会补上。 */
  agents: AgentName[];
  /** 员工名候选（reviews_to 的 datalist）。 */
  staffNames: string[];
  /** 保存成功或重新载入后：刷新员工、lint 与详情。 */
  onChanged: () => void;
  /** 当前是否在这个标签上；第一次切过来才发请求。 */
  active: boolean;
}

export function AdvancedTab({ name, agents, staffNames, onChanged, active }: AdvancedTabProps) {
  const t = useT();
  const lang = useLang();
  const notify = useToast();
  // 切到过就一直是 true：常驻面板不因为切走而卸载。
  const [started, setStarted] = useState(active);
  useEffect(() => {
    if (active) setStarted(true);
  }, [active]);

  const detail = useAsync<StaffDetail>(
    started ? () => api.staff.get(name) : null,
    `advanced:${name}`,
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

  const baseline = data === null ? null : formFromDetail(data);
  const dirty =
    values !== null &&
    baseline !== null &&
    JSON.stringify(profileEditBody(values)) !== JSON.stringify(profileEditBody(baseline));
  useDirty(`advanced:${name}`, t("profile.toml"), dirty, name);

  // 焦点先落在头衔上（与旧弹层一致），但只在表单第一次出现时抢一次：
  // values 每次按键都是新对象，依赖 [values] 会在打字时把焦点抢回来。
  const focusedRef = useRef(false);
  useEffect(() => {
    if (values === null || focusedRef.current) return;
    focusedRef.current = true;
    titleRef.current?.focus();
  }, [values]);

  const reload = () => {
    setConflict(null);
    setError(null);
    detail.reload();
  };

  const submit = async () => {
    if (values === null || data === null || detail.etag === null) return;
    if (titleMissing(values.title)) {
      setError({ message: t("Title is required"), hint: t("fill in Title, then try again"), hintLang: lang });
      return;
    }
    setError(null);
    setPending(true);
    try {
      await api.staff.edit(name, profileEditBody(values), detail.etag);
      notify({ text: t("profile.toml saved") });
      onChanged();
      detail.reload();
    } catch (err) {
      const info = explain(err, t, lang);
      if (err instanceof HttpError && err.conflict) setConflict(info);
      else setError(info);
    } finally {
      setPending(false);
    }
  };

  if (conflict !== null) {
    return (
      <div className="finding err" role="alert">
        <p>{t("profile.toml changed after you opened the form, so this save was not written.")}</p>
        <div>{conflict.message}</div>
        {conflict.hint ? (
          <div className="hint">
            {t("Hint: ")}
            <span lang={conflict.hintLang}>{conflict.hint}</span>
          </div>
        ) : null}
        <p className="muted">{t("Reload, then edit again.")}</p>
        <button type="button" className="btn primary" onClick={reload}>
          {t("Reload")}
        </button>
      </div>
    );
  }

  return (
    <>
      {detail.error !== null ? <FailureText failure={detail.error} /> : null}
      {data === null ? (
        detail.error === null ? <p className="muted">{t("Loading…")}</p> : null
      ) : (
        <>
          <p className="muted">
            {t("Saving rewrites the whole profile.toml; comments written by hand are not kept.")}
          </p>
          {values === null ? null : (
            <StaffForm
              hire={false}
              agents={agents.includes(data.agent) ? agents : [data.agent, ...agents]}
              names={staffNames}
              projectRoot={null}
              value={values}
              onChange={setValues}
              titleRef={titleRef}
              datalistId="edit-staff-names"
            />
          )}
          <div className="line">
            <button
              type="button"
              id="advanced-save"
              className="btn primary"
              disabled={pending || values === null || detail.etag === null || !dirty}
              onClick={() => void submit()}
            >
              {t("Save")}
            </button>
            <button type="button" className="btn" onClick={reload}>
              {t("Reload")}
            </button>
          </div>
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
        </>
      )}
    </>
  );
}
