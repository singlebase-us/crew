// 招聘与「编辑 profile.toml」共用表单的值和请求体（PLAN §4.6）。
//
// 单独放一个 .ts 文件：`make web-test` 用 node 直接跑，不经打包，导入不了 .tsx。

import type { AgentName, Effort, HireRequest, ProfileEdit, Scope, StaffDetail } from "../api/types";

/** 表单里的原始值：多行字段保持输入的换行，提交时再切成数组。 */
export interface StaffFormValues {
  name: string;
  agent: AgentName;
  /** `null` = 默认（不写进 profile.toml，用 agent 自己的默认）。 */
  effort: Effort | null;
  title: string;
  scope: Scope;
  projects: string;
  model: string;
  reviewsTo: string;
  skills: string;
  mcp: string;
  args: string;
}

/** 新建时的初值：scope 默认 global，推理强度默认，其余留空。 */
export function emptyStaffForm(agent: AgentName): StaffFormValues {
  return {
    name: "",
    agent,
    effort: null,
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
    // 后端还没加 `effort` 时这个键不存在：按默认处理，别让 undefined 进到 select 里。
    effort: detail.effort ?? null,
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

/** `PUT /api/staff/<name>` 的 body：可改的字段（含 agent 与推理强度），name 不在里面。 */
export function profileEditBody(values: StaffFormValues): ProfileEdit {
  return {
    agent: values.agent,
    title: values.title.trim(),
    model: orNull(values.model),
    effort: values.effort,
    scope: values.scope,
    projects: lines(values.projects),
    reviews_to: orNull(values.reviewsTo),
    skills: lines(values.skills),
    mcp: lines(values.mcp),
    args: lines(values.args),
  };
}

/** `POST /api/staff` 的 body。推理强度是默认时不传这个键。 */
export function hireBody(values: StaffFormValues): HireRequest {
  const { effort, ...rest } = profileEditBody(values);
  const body: HireRequest = { name: values.name.trim(), ...rest };
  if (effort !== null) body.effort = effort;
  return body;
}
