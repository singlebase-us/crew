// 招聘与「编辑 profile.toml」共用的字段表单（PLAN §4.6）。
//
// 两处只有招聘有「员工名」「agent」两个字段（编辑时 agent 不可改，见 AdvancedTab 的说明）。
// 字段名（`.field > .lbl` 的文本）是 verify-crew 填表脚本的定位依据，改文字要同步改
// `.claude/skills/verify-crew/references/features/{hire,lint}.md`。

import type { ReactNode, Ref } from "react";
import { useT } from "../i18n/I18nProvider";
import type { AgentName, HireRequest, ProfileEdit, Scope, StaffDetail } from "../api/types";

/** 表单里的原始值：多行字段保持输入的换行，提交时再切成数组。 */
export interface StaffFormValues {
  name: string;
  agent: AgentName;
  title: string;
  scope: Scope;
  projects: string;
  model: string;
  reviewsTo: string;
  skills: string;
  mcp: string;
  args: string;
}

/** 新建时的初值：scope 默认 global，其余留空。 */
export function emptyStaffForm(agent: AgentName): StaffFormValues {
  return {
    name: "",
    agent,
    title: "",
    scope: "global",
    projects: "",
    model: "",
    reviewsTo: "",
    skills: "",
    mcp: "",
    args: "",
  };
}

/** 把详情里的 profile 填进表单。 */
export function formFromDetail(detail: StaffDetail): StaffFormValues {
  return {
    name: detail.name,
    agent: detail.agent,
    title: detail.title,
    scope: detail.scope,
    projects: detail.projects.join("\n"),
    model: detail.model ?? "",
    reviewsTo: detail.reviews_to ?? "",
    skills: detail.skills.join("\n"),
    mcp: detail.mcp.join("\n"),
    args: detail.args.join("\n"),
  };
}

function lines(value: string): string[] {
  return value
    .split("\n")
    .map((line) => line.trim())
    .filter((line) => line.length > 0);
}

function orNull(value: string): string | null {
  const trimmed = value.trim();
  return trimmed === "" ? null : trimmed;
}

/** `PUT /api/staff/<name>` 的 body：只有可改的字段，agent 与 name 不在里面。 */
export function profileEditBody(values: StaffFormValues): ProfileEdit {
  return {
    title: values.title.trim(),
    model: orNull(values.model),
    scope: values.scope,
    projects: lines(values.projects),
    reviews_to: orNull(values.reviewsTo),
    skills: lines(values.skills),
    mcp: lines(values.mcp),
    args: lines(values.args),
  };
}

/** `POST /api/staff` 的 body。 */
export function hireBody(values: StaffFormValues): HireRequest {
  return { name: values.name.trim(), agent: values.agent, ...profileEditBody(values) };
}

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
  /** 招聘：多出「员工名」与「agent」两个字段。 */
  hire: boolean;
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
      {props.hire ? (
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
      ) : null}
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
