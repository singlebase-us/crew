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

/** 一条记忆。`until` 是 `YYYY-MM-DD`，`created` 同。 */
export interface MemoryEntry {
  id: string;
  text: string;
  project: string | null;
  source: string;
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
  text: string;
  project?: string | null;
  until?: string | null;
  source?: string | null;
  pinned?: boolean;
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
  memory_entry_chars: number;
  memory_total_chars: number;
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

// ---- Skill（§4.13）----

export type SkillStatusName =
  | "missing"
  | "duplicate"
  | "current"
  | "outdated"
  | "newer"
  | "modified"
  | "foreign";

export type OccupiedBy = "skillshare" | "symlink" | "dir" | "file";
export type DetectedVia = "path" | "dir";

export interface SkillHost {
  os: string;
  label: string;
  home: string;
}

export interface AgentStatus {
  name: AgentName;
  detected: boolean;
  via: DetectedVia | null;
}

export interface SkillTarget {
  dir: string;
  path: string;
  agents: AgentName[];
  detected: boolean;
  status: SkillStatusName;
  installed_version: string | null;
  occupied_by: OccupiedBy | null;
  link_target: string | null;
  duplicate_of: string | null;
  hint: string | null;
}

export interface SkillStatus {
  name: string;
  version: string;
  hash: string;
  targets: SkillTarget[];
}

/** `GET /api/skills`（= `crew skills status --json`）。 */
export interface SkillsReport {
  host: SkillHost;
  agents: AgentStatus[];
  skills: SkillStatus[];
}

export type SkillActionResultName =
  | "installed"
  | "upgraded"
  | "unchanged"
  | "skipped"
  | "refused"
  | "removed"
  | "absent";

export interface SkillActionResult {
  skill: string;
  path: string;
  agents: AgentName[];
  action: SkillActionResultName;
  status: SkillStatusName;
  error: string | null;
  hint: string | null;
}

/** `POST /api/skills/install|uninstall`（= `crew skills install|uninstall --json`）。 */
export interface SkillOutcome {
  host: SkillHost;
  results: SkillActionResult[];
}

/** `POST /api/render`。 */
export interface Rendered {
  html: string;
}
