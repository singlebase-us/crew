// 所有 `/api/*` 响应的 TypeScript 契约（PLAN §4.6–§4.13）。
//
// 字段以 `src/serve/` 里的序列化和对应命令的 `--json` 为准：Rust 侧改了输出，先改这里，
// 页面里的 `tsc` 会立刻报错。这是三个前端并行开发时的共同约定，不要各页面自己定义。

export type AgentName = "pi" | "claude" | "codex";
export type Scope = "global" | "project";
/** 推理强度（profile.toml 的 `effort`）；`null` = 不传，用 agent 自己的默认。 */
export type Effort = "low" | "medium" | "high" | "xhigh" | "max";

// ---- 员工（§4.6）----

/** `GET /api/staff` 的一行。 */
export interface StaffSummary {
  name: string;
  title: string;
  agent: AgentName;
  scope: Scope;
  memory_entries: number;
}

/** `GET /api/staff/<name>`。 */
export interface StaffDetail {
  name: string;
  title: string;
  agent: AgentName;
  model: string | null;
  effort: Effort | null;
  scope: Scope;
  projects: string[];
  skills: string[];
  mcp: string[];
  args: string[];
  memory_entries: number;
  memory_chars: number;
}

/** `POST /api/staff`（招聘）。 */
export interface HireRequest {
  name: string;
  agent: AgentName;
  title: string;
  scope?: Scope;
  projects?: string[];
  model?: string | null;
  /** 不传 = 用 agent 自己的默认。 */
  effort?: Effort;
  skills?: string[];
  mcp?: string[];
  args?: string[];
  /** 档案模板：省略 = `default`；侧栏空状态的「新建 Commander」用 `commander`（PLAN §4.31 后的招聘增补）。 */
  template?: HireTemplate;
  /** 当前界面语言（`zh-CN` / `en`）：serve 按它选模板的语言，不传时按 serve 所在系统猜。 */
  ui_lang?: string;
}

export type HireTemplate = "default" | "commander";

export interface Hired {
  name: string;
  title: string;
  agent: AgentName;
  scope: Scope;
  files: string[];
  /** 实际用的模板（旧 serve 没有这个字段）。 */
  template?: HireTemplate;
}

/** `PUT /api/staff/<name>`（编辑 profile.toml）。 */
export interface ProfileEdit {
  agent: AgentName;
  title: string;
  model: string | null;
  /** `null` = 删掉这一项，用 agent 自己的默认。 */
  effort: Effort | null;
  scope: Scope;
  projects: string[];
  skills: string[];
  mcp: string[];
  args: string[];
}

/** `POST /api/staff/<old>/rename` 的回复（与 `crew rename --json` 同一份，PLAN §4.28）。 */
export interface Renamed {
  from: string;
  name: string;
  /** 新的员工目录（绝对路径）。 */
  dir: string;
  relabeled: string[];
  /** 改名已完成后的提醒（改 hc label 失败等），给人看。 */
  warnings: string[];
}

/** `DELETE /api/staff/<name>`（删除员工），与 `crew delete --json` 相同。 */
export interface Deleted {
  name: string;
  /** 已删掉的员工目录（绝对路径）。 */
  dir: string;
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

/** `PUT /api/staff/<name>/docs/profile` 的一条保存提示：档案里重复了 profile.toml 的字段（DESIGN 第 30 条）。 */
export interface DocWarning {
  line: number;
  message: string;
}

/** `PUT /api/staff/<name>/docs/profile`。`warnings` 只是提示，保存已经落盘。 */
export interface SavedDoc {
  version: string;
  chars: number;
  warnings: DocWarning[];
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
  /**
   * 员工名（`crew.staff` label）：前台 `crew run` 跑在已有终端里时用它补名字（PLAN §4.8）。
   * 有名字的终端只有认领中（`claim == Live`）才带这个字段——网页 shell（`shell-<n>`）认领后
   * 同时有 `name` 和 `staff`，标签名靠它显示员工名（`src/hc/instances.rs::with_staff`）。
   */
  staff?: string | null;
  /** 用户起的显示名（`crew.alias` label，`crew alias` 写的）；没有改名时是 `null`。 */
  alias?: string | null;
  agent?: string | null;
  status?: string | null;
  state?: string | null;
  /** hc 的轮次：每离开一次 working 加 1（`hc ls` 原样）；旧 hc 没有这个键。 */
  turn?: number | null;
  /** 已读标签 `herdr.seen`（PLAN §4.8）：人最后看过的轮次；没有这个标签时为 `null`，旧 serve 没有这个键。 */
  seen_turn?: number | null;
  where?: string | null;
  cwd?: string | null;
  parent?: string | null;
  /** 在干什么（hc 标签 `crew.doing`，PLAN §4.33）；没有时为 `null`，旧 serve 没有这个键。 */
  doing?: string | null;
  /** 汇报对象（`crew.reports_to` 解析后）；没有汇报标签时为 `null`。 */
  reports_to?: ReportTo | null;
  /** 本任务的对接人（实例名，`crew.liaison`）。 */
  liaisons?: string[];
}

/**
 * 汇报对象（PLAN §4.33.1）。`source`：`label` = 标签指向的实例在岗；`commander` / `parent` = 有标签但那个
 * 实例不在了，退到 Commander、再退到启动者。
 */
export interface ReportTo {
  name: string | null;
  address: string;
  source: ReportSource;
}

export type ReportSource = "label" | "commander" | "parent";

export interface InstanceParent {
  address: string;
  name: string | null;
  /** 同 `HcTerminal.staff`：组头没有终端名时，`crew.staff` label 说它属于哪个员工。 */
  staff?: string | null;
  /** 同 `HcTerminal.alias`：用户给组头起的显示名。 */
  alias?: string | null;
  agent: string | null;
  status: string | null;
  state: string | null;
  /** hc 的轮次：每离开一次 working 加 1（`hc ls` 原样）；旧 hc 没有这个键。 */
  turn?: number | null;
  /** 已读标签 `herdr.seen`（PLAN §4.8）：人最后看过的轮次；没有这个标签时为 `null`，旧 serve 没有这个键。 */
  seen_turn?: number | null;
  where: string | null;
  /** `null` = 全量列表拿不到，父终端是否存在未知。 */
  present: boolean | null;
  doing?: string | null;
  reports_to?: ReportTo | null;
  liaisons?: string[];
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
  /**
   * 网页新开的 shell（`hc ls --label crew.shell=1`，PLAN §4.26 WB1）；读不到时为 `null`，WB1 之前的 serve
   * 没有这个键。
   */
  shells?: HcTerminal[] | null;
}

// ---- 终端查看（PLAN §4.23）----

/**
 * `GET /api/terminals/<addr>/screen`：`hc read --json` 的原样结构（M0）。
 * `text` 是带转义序列的原始屏幕文本，解码交给终端；`complete` 为假表示 hc 只取了一部分。
 */
export interface TerminalScreen {
  complete: boolean;
  how: string;
  text: string;
}

/**
 * `POST /api/terminals`：网页新开的 shell（PLAN §4.26 WB1）。`cwd` 是服务端校验并 canonicalize 之后的
 * 起点目录（省略时为项目根）；`name` 是 `shell-<n>` 形式的名字，只用于显示，接回只按地址（评审 R1）。
 */
export interface OpenedShell {
  address: string;
  name: string;
  cwd: string;
}

/**
 * `GET /api/terminals/<addr>/cwd`（PLAN §4.26 WK4-cwd）：终端此刻的目录。
 * `source` 说这个目录是哪来的：`foreground` 是前台进程的实时目录（`hc get` 的 `foreground.cwd`，随 `cd` 变），
 * `launch` 是回退到启动目录（`hc ls` 的 `cwd`）。
 */
export interface TerminalCwd {
  address: string;
  cwd: string;
  source: "foreground" | "launch";
}

/** `POST /api/terminals/<addr>/kill`：结束时回显被结束的地址（PLAN §4.23 第 16 项）。 */
export interface Ended {
  address: string;
}

/** `POST /api/terminals/<地址>/alias`（PLAN §4.8）：`alias` 是新显示名，`null` 表示回到实例名。 */
export interface Aliased {
  address: string;
  alias: string | null;
}

/** `POST /api/terminals/<地址>/seen`（PLAN §4.23 第 18 项）：`seen_turn` 是写后的已读轮次，`written` = 这次写了。 */
export interface SeenReply {
  address: string;
  seen_turn: number;
  written: boolean;
}

/** `POST /api/render`。 */
export interface Rendered {
  html: string;
}

// ---- 协作图（§4.16）----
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
  /** 用户起的显示名（`crew.alias` label）；没有改名时是 `null`。 */
  alias: string | null;
  where: string | null;
  agent: string | null;
  state: string | null;
  /** hc 原样值，不归一。 */
  status: string | null;
  /** hc 的轮次：每离开一次 working 加 1（`hc ls` 原样）；旧 hc 没有这个键。 */
  turn?: number | null;
  /** 已读标签 `herdr.seen`（PLAN §4.8）：人最后看过的轮次；没有这个标签时为 `null`，旧 serve 没有这个键。 */
  seen_turn?: number | null;
  /** hc label `crew.staff`；`hc get` 失败时为 `null`。 */
  staff: string | null;
  title: string | null;
  /** profile 配置的模型；没写或员工已删除时为 `null`。 */
  model: string | null;
  /** 在干什么（`crew.doing`）；旧 serve 没有这个键。 */
  doing?: string | null;
  /** 汇报对象的地址（PLAN §4.33.3）；`null` = 没有汇报标签，图上不连线。 */
  reports_to?: string | null;
  report_source?: ReportSource | null;
  /** 这次工作的时长记录（PLAN §4.38）；serve 没看全、空闲以外的不知道、程序已退出时为 `null`，旧 serve 没有这个键。 */
  work?: FlowWork | null;
}

/**
 * 一次工作的时长记录（PLAN §4.38.4）：总时长 = `worked_ms` + 进行中那一段（`since_ms` 起到现在）。
 * 受阻的时间不算；`since_ms` 是 serve 那台机器的钟（毫秒），不在 working 时为 `null`。
 */
export interface FlowWork {
  worked_ms: number;
  since_ms: number | null;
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


/** `GET /api/config`：config.toml 的只读视图。 */
export interface ConfigError {
  message: string;
  hint: string;
}

/** 一条 `toolExposure`：工具名 → 取值（`"*"` 是默认）。 */
export interface ConfigToolExposure {
  tool: string;
  exposure: string;
}

/**
 * 一个 MCP 服务器。`env` / `headers` 只给键名，值永远不出现在响应里（可能装着 token）。
 */
export interface ConfigServer {
  name: string;
  command: string | null;
  args: string[];
  url: string | null;
  exposure: string | null;
  tool_exposure: ConfigToolExposure[];
  env_keys: string[];
  header_keys: string[];
}

/** `GET /api/config`。文件不存在时 `exists: false`、`servers: []`。 */
export interface ConfigView {
  path: string;
  exists: boolean;
  valid: boolean;
  /** 解析失败时的 `{message, hint}`；成功时为 `null`。 */
  error: ConfigError | null;
  servers: ConfigServer[];
}

// ---- worktree 改动（crew-rs#327，ADR 0011 §3.6，用户 2026-12-09 改：只看本分支自己）----
//
// 不和任何别的分支比较：「改动」= 工作区相对本分支 HEAD 的未提交改动（含已暂存），「历史」= 本分支的 `git log`。
// 所以没有基线、没有 ahead / behind。接口契约由 `crew serve` 实现（ADR 0011 §3.8）。

/** 一个实例 worktree 的状态（ADR 0011 §3.10）。`ok` 之外的状态下 `files` 可为 `null`，`reason` 给一行英文。 */
export type ChangesState = "ok" | "gone" | "no_git" | "not_git" | "other_project" | "budget" | "overflow" | "unborn" | "error";

/** `GET /api/changes` 里的一个实例（左栏徽标用）。 */
export interface ChangesSummary {
  address: string;
  name: string | null;
  /** 当前分支；detached HEAD 时为 `null`。 */
  branch: string | null;
  cwd: string;
  /** `checkout` = 终端开在项目自己的检出里，不是 linked worktree。 */
  kind: "worktree" | "checkout";
  state: ChangesState;
  /** 未提交的改动文件数（tracked 有变化 + untracked，同一文件已暂存又改过只算一个）。 */
  files: number | null;
  reason: string | null;
}

/** `GET /api/changes`。 */
export interface ChangesList {
  worktrees: ChangesSummary[];
}

/**
 * 一个改动文件。`x` / `y` 是 `git status --porcelain=v2` 的索引列与工作区列（`.` = 没变，`?` = untracked）；
 * 同一文件两处都有时分别出现在「已暂存」与「未暂存」两组（`staged` 区分）。
 */
export interface ChangeFile {
  path: string;
  /** 重命名 / 复制的旧路径；取它的 diff 时要一起带上。 */
  orig_path: string | null;
  x: string;
  y: string;
  staged: boolean;
  additions: number | null;
  deletions: number | null;
  binary: boolean;
}

/** `GET /api/changes/<address>`：Summary 的全部字段 + 未提交的文件表。 */
export interface ChangesDetail extends ChangesSummary {
  project: string;
  worktree: string;
  detached: boolean;
  /** HEAD 的 sha；还没有第一个提交（`unborn`）时为 `null`。 */
  head: string | null;
  file_list: ChangeFile[];
  /** 服务端截到 200 条时为真；`files` 仍是真实总数。 */
  files_truncated: boolean;
}

export interface ChangeCommit {
  sha: string;
  /** 父提交（`git log --format=%P`）；合并提交有两个以上，第一个是主线。根提交为空。侧栏的提交图按它画线。 */
  parents: string[];
  short: string;
  subject: string;
  author_name: string;
  /** RFC 3339。 */
  author_time: string;
  files: number;
  insertions: number;
  deletions: number;
}

/** `GET /api/changes/<address>/log?skip=<n>&limit=<n>`：本分支的提交历史（`git log HEAD`，新的在前）。 */
export interface CommitLog {
  commits: ChangeCommit[];
  /** 后面还有更早的提交。 */
  has_more: boolean;
}

/**
 * `GET /api/changes/<address>/files?commit=<sha>`：某个提交的说明与它改了哪些文件（整页看这个提交时用）。
 * `sha` 必须出现在本分支的历史里。
 */
export interface CommitFiles {
  sha: string;
  commit: ChangeCommit;
  files: ChangeFile[];
  files_truncated: boolean;
}

export interface DiffRow {
  /** `" "` 上下文、`"+"` 新增、`"-"` 删除、`"\\"`（`\ No newline at end of file`）。 */
  kind: " " | "+" | "-" | "\\";
  text: string;
  old: number | null;
  new: number | null;
}

export interface DiffHunk {
  old_start: number;
  old_lines: number;
  new_start: number;
  new_lines: number;
  /** `@@ … @@` 后面 git 给的函数 / 标题行。 */
  section: string | null;
  rows: DiffRow[];
}

/**
 * `GET /api/changes/<address>/image?path=<rel>&side=old|new[&orig=<rel>][&staged=1][&commit=<sha>]`：图片文件某一侧的
 * 原始字节（base64），整页的图片对比用。`side` 的含义同 diff 的两边：未暂存是「索引 → 工作区」，已暂存是「HEAD →
 * 索引」，提交是「父提交 → 这个提交」；重命名的 old 侧按 `orig` 取。超过上限（5 MiB）时 `data` 为 `null`、
 * `too_large: true`，只给大小。页面不经 URL 加载它（CSP `img-src 'self'`），见 `changes/ImageDiff.tsx`。
 */
export interface ImageBlob {
  path: string;
  side: "old" | "new";
  /** `image/png`、`image/svg+xml` …（服务端按内容嗅探，不只看扩展名）。 */
  mime: string;
  size: number;
  too_large: boolean;
  data: string | null;
}

/**
 * `GET /api/changes/<address>/diff?path=<rel>[&orig=<rel>][&staged=1][&commit=<sha>]`：一次一个文件。
 * 没有 `commit` 时是工作区相对 HEAD（`staged=1` 是已暂存那一份）；有 `commit` 时是那个提交相对它的父提交。
 */
export interface FileDiff {
  path: string;
  commit: string | null;
  binary: boolean;
  /** 冲突中的文件（索引里还有未解决的合并阶段，PLAN §4.40.3）：此时 `hunks` 为空，页面只显示冲突提示。 */
  unmerged: boolean;
  /** 文件超过读取上限（untracked 1 MiB），只给大小。 */
  too_large: boolean;
  size: number | null;
  /** 超过 400 KB / 5000 行 / 单行 2000 字符时截断。 */
  truncated: boolean;
  additions: number;
  deletions: number;
  hunks: DiffHunk[];
}
