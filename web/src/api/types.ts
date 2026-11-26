// 所有 `/api/*` 响应的 TypeScript 契约（PLAN §4.6–§4.13）。
//
// 字段以 `src/serve/` 里的序列化和对应命令的 `--json` 为准：Rust 侧改了输出，先改这里，
// 页面里的 `tsc` 会立刻报错。这是三个前端并行开发时的共同约定，不要各页面自己定义。

export type AgentName = "pi" | "claude" | "codex";
export type Scope = "global" | "project";

// ---- 员工（§4.6）----

/** `GET /api/staff` 的一行。 */
export interface StaffSummary {
  name: string;
  title: string;
  agent: AgentName;
  scope: Scope;
  memory_entries: number;
}

/** `GET /api/staff/<name>`。`handoff_file` 是相对 `CREW_HOME` 的路径。 */
export interface StaffDetail {
  name: string;
  title: string;
  agent: AgentName;
  model: string | null;
  reviews_to: string | null;
  scope: Scope;
  projects: string[];
  skills: string[];
  mcp: string[];
  args: string[];
  memory_entries: number;
  memory_chars: number;
  handoff: boolean;
  handoff_file: string | null;
}

/** `POST /api/staff`（招聘）。 */
export interface HireRequest {
  name: string;
  agent: AgentName;
  title: string;
  scope?: Scope;
  projects?: string[];
  model?: string | null;
  reviews_to?: string | null;
  skills?: string[];
  mcp?: string[];
  args?: string[];
}

export interface Hired {
  name: string;
  title: string;
  agent: AgentName;
  scope: Scope;
  files: string[];
}

/** `PUT /api/staff/<name>`（编辑 profile.toml）。 */
export interface ProfileEdit {
  title: string;
  model: string | null;
  scope: Scope;
  projects: string[];
  reviews_to: string | null;
  skills: string[];
  mcp: string[];
  args: string[];
}

/** `DELETE /api/staff/<name>`（归档）。 */
export interface Archived {
  name: string;
  archived_to: string;
}

// ---- 记忆（§4.7）----

/** 一条记忆。`until` 是 `YYYY-MM-DD`，`created` 同；`title` 是 MI2 之前写的旧条目才会为 `null`。 */
export interface MemoryEntry {
  id: string;
  title: string | null;
  text: string;
  project: string | null;
  /** 没填来源时是 `null`（服务端 `entry_json` 原样输出 `Option`）。 */
  source: string | null;
  created: string;
  until: string | null;
  pinned: boolean;
}

/** `GET /api/staff/<name>/memory`：多一个 `injected`（是否会注入当前项目）。 */
export interface MemoryRow extends MemoryEntry {
  injected: boolean;
}

export type MemoryAction = "add" | "update" | "retire" | "undo";

/** 一次记忆写操作的结果；retire 后 `entry` 为 `null`。 */
export interface MemoryApplied {
  op: string;
  action: MemoryAction;
  id: string;
  entry: MemoryEntry | null;
}

/** `GET /api/staff/<name>/memory/log`。 */
export interface LogRecord {
  op: string;
  ts: string;
  by: string;
  action: MemoryAction;
  id: string;
  before: MemoryEntry | null;
  after: MemoryEntry | null;
  undo_of: string | null;
  undone: boolean;
}

export interface NewMemory {
  title: string;
  text: string;
  project?: string | null;
  until?: string | null;
  source?: string | null;
  pinned?: boolean;
  /** 声明「不是同一件事」的已有条目 id：必须覆盖 409 里列出的全部候选。 */
  not_same_as?: string[];
}

/** `PUT /api/staff/<name>/memory/<id>` 里可改的字段（不带 `base`）；只发改了的。 */
export interface MemoryPatch {
  title?: string;
  text?: string;
}

/** `POST …/memory` 遇到相似条目时的 409：`{error, hint, similar}` 里的一项。 */
export interface SimilarCandidate {
  id: string;
  title: string | null;
  score: number;
}

// ---- 文档（§4.9、§4.10）----

/** `GET /api/staff/<name>/docs/profile`。`html` 是 Rust 侧渲染好的。 */
export interface Doc {
  text: string;
  html: string;
  exists: boolean;
  version: string;
}

/** `GET /api/staff/<name>/docs/handoff`：多一个 `project`（项目 key）。 */
export interface HandoffDoc extends Doc {
  project: string;
}

/** `PUT /api/staff/<name>/docs/profile`。 */
export interface SavedDoc {
  version: string;
  chars: number;
}

/** `PUT|DELETE /api/staff/<name>/docs/handoff`。 */
export interface HandoffWritten {
  project: string;
  path: string | null;
  prev: string | null;
  chars: number;
  written: boolean;
  cleared: boolean;
  rotated: boolean;
}

// ---- lint（§4.6）----

/** `GET /api/lint` 的一条。`path` 相对 `CREW_HOME`，如 `staff/fe-dev/profile.toml`。 */
export interface LintFinding {
  path: string;
  message: string;
  hint: string;
}

// ---- meta（§4.6）----

export interface Limits {
  /** 有标题的条目的正文上限。 */
  memory_entry_chars: number;
  memory_title_chars: number;
  /** 没有标题的条目的正文上限。 */
  memory_untitled_chars: number;
  /** 注入成本上限：有标题且没置顶按标题字数算，其余按正文。 */
  memory_inject_chars: number;
  memory_entries: number;
  handoff_chars: number;
  profile_md_chars: number;
}

export interface Meta {
  project: { root: string; key: string };
  actor: string;
  limits: Limits;
  agents: AgentName[];
}

// ---- 在岗实例（§4.8）----

/** `hc ls --json` 的一个终端（只列我们读的字段，其余字段原样透传）。 */
export interface HcTerminal {
  address: string;
  name?: string | null;
  agent?: string | null;
  status?: string | null;
  state?: string | null;
  where?: string | null;
  cwd?: string | null;
  parent?: string | null;
}

export interface InstanceParent {
  address: string;
  name: string | null;
  agent: string | null;
  status: string | null;
  state: string | null;
  where: string | null;
  /** `null` = 全量列表拿不到，父终端是否存在未知。 */
  present: boolean | null;
}

export interface InstanceNode {
  address: string;
  /** 父子关系成环，已在这里断开。 */
  cycle?: boolean;
  children: InstanceNode[];
}

export interface InstanceGroup {
  parent: InstanceParent | null;
  children: InstanceNode[];
}

/** `GET /api/instances`：`hc ls --json --label crew=1` 原样 + `tree`。 */
export interface Instances {
  terminals: HcTerminal[];
  tree: InstanceGroup[];
}

/** `POST /api/render`。 */
export interface Rendered {
  html: string;
}

// ---- 协作图（§4.16、§4.17）----
//
// 网页专用的视图，没有对应的 CLI 命令；字段是 hc 的原样值，归一在 `web/src/flow/model.ts` 做。

/** `GET /api/flow/graph` 的一个节点：crew 实例（`staff`）或组头（`root`）。 */
export interface FlowGraphNode {
  address: string;
  kind: "root" | "staff";
  parent: string | null;
  /** 组头是否还在 hc 里；`null` = 全量列表拿不到，未知（同 `InstanceParent.present`）。 */
  present: boolean | null;
  /** 父子关系成环，已在这里断开（`parent` 为 `null`）。 */
  cycle: boolean;
  name: string | null;
  where: string | null;
  agent: string | null;
  state: string | null;
  /** hc 原样值，不归一。 */
  status: string | null;
  /** hc label `crew.staff`；`hc get` 失败时为 `null`。 */
  staff: string | null;
  title: string | null;
  /** profile 配置的模型；没写或员工已归档时为 `null`。 */
  model: string | null;
}

/** 挂在节点下、本身不是节点的 live 终端。 */
export interface FlowGraphOther {
  address: string;
  parent: string;
  /** `agent_not_crew`：pi / claude / codex 但没有 `crew=1`，违规提示（DESIGN 第 3 条）。 */
  kind: "terminal" | "agent_not_crew";
  name: string | null;
  agent: string | null;
  state: string | null;
  where: string | null;
}

/** `GET /api/flow/graph`。`others` 为 `null` = `hc ls --json --all` 失败，未知。 */
export interface FlowGraphReply {
  generated_ms: number;
  nodes: FlowGraphNode[];
  others: FlowGraphOther[] | null;
}

export interface FlowSessionLocation {
  match: "exact" | "guess" | "none";
  by: "label" | "codex_window" | "cwd" | null;
  file: string | null;
}

export type FlowParse =
  | { status: "ok"; format: string; read_bytes: number; skipped_bytes: number }
  | { status: "format_changed"; format: string; missing: string[]; bad_rows: number; rows: number }
  | { status: "not_located"; hint: string }
  | { status: "unsupported" }
  | { status: "error"; error: string; hint: string };

/** `/api/flow/activity` 的 `sessions[]`：每个节点一条。 */
export interface FlowActivitySession {
  address: string;
  agent: string | null;
  /** 会话里最后一次出现的模型；读不出时为 `null`。 */
  model: string | null;
  session: FlowSessionLocation;
  parse: FlowParse;
}

/** 一个方向一条消息连线；`count` 是已读部分里的次数。 */
export interface FlowActivityEdge {
  from: string;
  to: string;
  count: number;
  last_ms: number;
  seen_by: "sender" | "receiver";
}

export type FlowActivityItem =
  | { address: string; ts_ms: number; kind: "tool"; tool: string; hint: string | null; repeat?: number }
  | { address: string; ts_ms: number; kind: "send"; to: string; to_address: string | null; repeat?: number }
  | { address: string; ts_ms: number; kind: "recv"; from: string; repeat?: number };

/** `GET /api/flow/activity`（FL2）；没合并时是 404。 */
export interface FlowActivityReply {
  generated_ms: number;
  sessions: FlowActivitySession[];
  edges: FlowActivityEdge[];
  activity: FlowActivityItem[];
}
