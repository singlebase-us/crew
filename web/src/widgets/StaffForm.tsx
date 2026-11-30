// 招聘与「编辑 profile.toml」共用的字段表单（PLAN §4.6）。
//
// 两处只差「员工名」：只有招聘有。agent 与推理强度两处都能选（用户 2026-11-30）。
// 值与请求体在 `staffFormValues.ts`，档位在 `effort.ts`（都有单测）。
// 字段名（`.field > .lbl` 的文本）是 verify-crew 填表脚本的定位依据，改文字要同步改
// `.claude/skills/verify-crew/references/features/{hire,lint}.md`。

import type { ReactNode, Ref } from "react";
import { useT } from "../i18n/I18nProvider";
import type { AgentName, Scope } from "../api/types";
import { EFFORTS, effortFromSelect, effortToSelect } from "./effort";
import type { StaffFormValues } from "./staffFormValues";

function Field({ label, help, children }: { label: string; help?: string; children: ReactNode }) {
  return (
    <label className="field">
      <span className="lbl">{label}</span>
      {children}
      {help === undefined ? null : <span className="help faint">{help}</span>}
    </label>
  );
}

export interface StaffFormProps {
  /** 招聘：多出「员工名」字段。 */
  hire: boolean;
  /** agent 下拉框的选项（`meta.agents`）。 */
  agents: AgentName[];
  /** 员工名候选（reviews_to 的 datalist）。 */
  names: string[];
  /** projects 的占位提示用当前项目根。 */
  projectRoot: string | null;
  value: StaffFormValues;
  onChange: (next: StaffFormValues) => void;
  /** 招聘时旧版把焦点放在员工名上。 */
  nameRef?: Ref<HTMLInputElement>;
  /** 编辑 profile 时旧版把焦点放在「头衔」上。 */
  titleRef?: Ref<HTMLInputElement>;
  /** datalist 的 id：同时只会有其中一个弹层，但 id 不能重复。 */
  datalistId: string;
}

export function StaffForm(props: StaffFormProps) {
  const t = useT();
  const { value } = props;
  const set = <K extends keyof StaffFormValues>(key: K) => {
    return (next: StaffFormValues[K]) => props.onChange({ ...value, [key]: next });
  };

  return (
    <div className="form">
      <datalist id={props.datalistId}>
        {props.names.map((name) => (
          <option key={name} value={name} />
        ))}
      </datalist>
      {props.hire ? (
        <Field label={t("Staff name")} help={t("Lowercase letters, digits, - and _")}>
          <input
            ref={props.nameRef}
            type="text"
            className="text mono"
            placeholder="fe-dev"
            spellCheck={false}
            value={value.name}
            onChange={(event) => set("name")(event.target.value)}
          />
        </Field>
      ) : null}
      <Field label="agent">
        <select
          className="text"
          value={value.agent}
          onChange={(event) => set("agent")(event.target.value as AgentName)}
        >
          {props.agents.map((agent) => (
            <option key={agent} value={agent}>
              {agent}
            </option>
          ))}
        </select>
      </Field>
      <Field
        label={t("Reasoning effort")}
        help={t("Default uses the agent's own setting")}
      >
        <select
          className="text"
          value={effortToSelect(value.effort)}
          onChange={(event) => set("effort")(effortFromSelect(event.target.value))}
        >
          <option value="">{t("Default")}</option>
          {EFFORTS.map((effort) => (
            <option key={effort} value={effort}>
              {effort}
            </option>
          ))}
        </select>
      </Field>
      <Field label={t("Title")} help={t("Required. The name people see for this staff member; any language")}>
        <input
          ref={props.titleRef}
          type="text"
          className="text"
          required
          aria-required="true"
          value={value.title}
          onChange={(event) => set("title")(event.target.value)}
        />
      </Field>
      <Field label="scope">
        <select
          className="text"
          value={value.scope}
          onChange={(event) => set("scope")(event.target.value as Scope)}
        >
          <option value="global">{t("global (all projects)")}</option>
          <option value="project">{t("project (only the listed projects)")}</option>
        </select>
      </Field>
      <Field label="projects" help={t("One absolute path per line; required when scope = project")}>
        <textarea
          className="text mono"
          rows={2}
          spellCheck={false}
          placeholder={props.projectRoot ?? "/home/u/app"}
          value={value.projects}
          onChange={(event) => set("projects")(event.target.value)}
        />
      </Field>
      <Field label="model" help={t("Leave empty to use the agent's default model")}>
        <input
          type="text"
          className="text mono"
          spellCheck={false}
          value={value.model}
          onChange={(event) => set("model")(event.target.value)}
        />
      </Field>
      <Field label="reviews_to" help={t("Reviews to: existing staff names, may be empty")}>
        <input
          type="text"
          className="text mono"
          list={props.datalistId}
          spellCheck={false}
          value={value.reviewsTo}
          onChange={(event) => set("reviewsTo")(event.target.value)}
        />
      </Field>
      <Field label="skills" help={t("One skill name or absolute path per line")}>
        <textarea
          className="text mono"
          rows={2}
          spellCheck={false}
          value={value.skills}
          onChange={(event) => set("skills")(event.target.value)}
        />
      </Field>
      <Field
        label="mcp"
        help={t("One name per line, defined in the staff member's mcp.toml or in [mcp.*] of config.toml; names in the staff member's mcp.toml load automatically and need not be listed")}
      >
        <textarea
          className="text mono"
          rows={2}
          spellCheck={false}
          value={value.mcp}
          onChange={(event) => set("mcp")(event.target.value)}
        />
      </Field>
      <Field label="args" help={t("One extra argument per line; must not contain adapter arguments such as --model")}>
        <textarea
          className="text mono"
          rows={2}
          spellCheck={false}
          value={value.args}
          onChange={(event) => set("args")(event.target.value)}
        />
      </Field>
    </div>
  );
}
