// mock 后端的样例数据（开发专用，见 docs/dev/frontend.md「mock 模式」）。改这里就改界面看到的数据：
// 保存后 vite 热更新会整页重载，mock 后端从这份数据重新开始（写操作只改内存，不落盘）。
//
// 类型来自 `web/src/api/types.ts`：serve 的接口变了，这里 `tsc` 会报错，跟着改。
//
// `crew.doing` 的真实上限是 32 列（`src/hc/report.rs` 的 `DOING_MAX_COLUMNS`，超出直接拒绝，不截断），
// 这只约束员工自己写的 doing；派活时缺省取的任务标题整句照写、不截断（用户 2026-12-09），
// 所以 m2 这种超长的 doing 是真会出现的。m1 是一条正好 32 列的（常见情况），m2 故意超长（整句标题，
// 左栏必须右端渐变淡出、不出现「…」），m3 是短短语，m4 没有 doing。四种都要看过。

import type {
  ConfigView,
  FlowGraphReply,
  Instances,
  LintFinding,
  Meta,
  MemoryRow,
  StaffDetail,
} from "../../src/api/types.ts";

export const meta: Meta = {
  project: { root: "/home/dev/crew-rs", key: "mock-project" },
  actor: "human",
  limits: {
    memory_entry_chars: 800,
    memory_title_chars: 60,
    memory_untitled_chars: 200,
    memory_inject_chars: 4000,
    memory_entries: 40,
    profile_md_chars: 4000,
  },
  agents: ["pi", "claude", "codex"],
};

export const staff: StaffDetail[] = [
  {
    name: "commander",
    title: "Commander",
    agent: "pi",
    model: null,
    effort: null,
    scope: "global",
    projects: [],
    skills: ["teamup"],
    mcp: [],
    args: [],
    memory_entries: 2,
    memory_chars: 120,
  },
  {
    name: "fe-dev",
    title: "Frontend developer",
    agent: "claude",
    model: "claude-opus-5-5",
    effort: "medium",
    scope: "project",
    projects: ["/home/dev/crew-rs"],
    skills: [],
    mcp: ["crew"],
    args: [],
    memory_entries: 1,
    memory_chars: 64,
  },
  {
    name: "be-dev",
    title: "Backend developer",
    agent: "codex",
    model: null,
    effort: "high",
    scope: "global",
    projects: [],
    skills: [],
    mcp: [],
    args: [],
    memory_entries: 0,
    memory_chars: 0,
  },
];

export const profiles: Record<string, string> = {
  commander: "# commander\n\n- One-line role: the user's single point of contact.\n",
  "fe-dev": "# fe-dev\n\n- One-line role: builds the web page.\n\n## Checklist\n\n- effects clean up\n- no inline styles\n",
  "be-dev": "# be-dev\n\n- One-line role: builds crew serve.\n",
};

export const memory: Record<string, MemoryRow[]> = {
  commander: [
    {
      id: "a1b2",
      title: "Before merging: rerun make check on the rebased branch",
      text: "main may have moved; a green check on the old base proves nothing.",
      project: "/home/dev/crew-rs",
      source: "commander, 2026-12-01",
      created: "2026-12-01",
      until: null,
      pinned: false,
      injected: true,
    },
    {
      id: "c3d4",
      title: "Staff reports go to crew-rs-work/reports",
      text: "Never inside the repository.",
      project: null,
      source: null,
      created: "2026-11-28",
      until: null,
      pinned: true,
      injected: true,
    },
  ],
  "fe-dev": [
    {
      id: "e5f6",
      title: "Test focus fixes with key-by-key typing",
      text: "fill() sets the value at once and hides focus theft.",
      project: null,
      source: null,
      created: "2026-11-30",
      until: null,
      pinned: false,
      injected: true,
    },
  ],
  "be-dev": [],
};

export const lint: LintFinding[] = [
  {
    path: "staff/be-dev/profile.toml",
    message: "PROFILE.md repeats the agent field from profile.toml",
    hint: "this is a sample finding from the mock backend",
  },
];

// 2026-12-08：两个顶层组（m1、m5）用来演示组头之间的拖动排序和跨组的实例行（m6）。
export const instances: Instances = {
  terminals: [
    { address: "m1", name: "commander", agent: "pi", status: "working", state: "live", where: "crew-rs", cwd: "/home/dev/crew-rs", parent: null, doing: "Reviewing sidebar wrap for fe ok", reports_to: null, liaisons: [] },
    {
      address: "m2",
      name: "fe-dev-sidebar",
      agent: "claude",
      status: "idle",
      state: "live",
      where: "crew-rs",
      cwd: "/home/dev/crew-rs/.crew/worktrees/sidebar",
      parent: "m1",
      doing: "Making the sidebar show each agent's full doing text under its name instead of cutting it off with an ellipsis, and checking that selection, hover and drag reordering still work",
      reports_to: { name: "be-dev-api", address: "m3", source: "label" },
      liaisons: [],
    },
    { address: "m3", name: "be-dev-api", agent: "codex", status: "blocked", state: "live", where: "crew-rs", cwd: "/home/dev/crew-rs", parent: "m1", doing: "Reviewing fe-dev's sidebar branch", reports_to: { name: "commander", address: "m1", source: "label" }, liaisons: [] },
    { address: "m4", name: "fe-dev-old", agent: "claude", status: "done", turn: 1, seen_turn: 0, state: "live", where: "crew-rs", cwd: "/home/dev/crew-rs", parent: "m1", doing: null, reports_to: null, liaisons: [] },
    { address: "m5", name: "t12j", agent: "claude", status: "idle", state: "live", where: "crew-rs", cwd: "/home/dev/crew-rs", parent: null, doing: "Keeping the backend green", reports_to: null, liaisons: [] },
    { address: "m6", name: "carol-crew-rs", agent: "pi", status: "working", state: "live", where: "crew-rs", cwd: "/home/dev/crew-rs", parent: "m5", doing: null, reports_to: { name: "t12j", address: "m5", source: "label" }, liaisons: [] },
    // 刚派出去、hc 还没认出 agent 的实例（用户 2026-12-09）：agent 还是前台程序 `zsh`、status 为空，
    // 图标按员工档案（be-dev → codex）画，状态显示「启动中」（PLAN §4.8）。它和 m2 开在同一个 worktree 里：
    // 两者之间切换时右栏不重新加载（crew-rs#438）。
    { address: "m7", name: "be-dev-new", agent: "zsh", status: null, state: "live", where: "crew-rs", cwd: "/home/dev/crew-rs/.crew/worktrees/sidebar", parent: "m1", doing: null, reports_to: null, liaisons: [] },
  ],
  tree: [
    {
      parent: { address: "m1", name: "commander", agent: "pi", status: "working", state: "live", where: "crew-rs", present: true, doing: "Reviewing sidebar wrap for fe ok", reports_to: null, liaisons: [] },
      children: [
        { address: "m2", children: [] },
        { address: "m3", children: [] },
        { address: "m4", children: [] },
        { address: "m7", children: [] },
      ],
    },
    {
      parent: { address: "m5", name: "t12j", agent: "claude", status: "idle", state: "live", where: "crew-rs", present: true, doing: "Keeping the backend green", reports_to: null, liaisons: [] },
      children: [{ address: "m6", children: [] }],
    },
  ],
  shells: [{ address: "s1", name: "shell-1", agent: null, status: null, state: "live", where: "crew-rs", cwd: "/home/dev", parent: null }],
};

export const flow: FlowGraphReply = {
  generated_ms: 0,
  nodes: [
    // 汇报关系三层：commander ← be-dev-api ← fe-dev-sidebar；fe-dev-old 没有汇报标签，不连线（PLAN §4.33.3）。
    { address: "m1", kind: "staff", parent: null, present: true, cycle: false, alias: null, name: "commander", where: "crew-rs", agent: "pi", state: "live", status: "working", staff: "commander", title: "Commander", model: null, doing: "Planning the report tree", reports_to: null, report_source: null },
    { address: "m3", kind: "staff", parent: "m1", present: true, cycle: false, alias: null, name: "be-dev-api", where: "crew-rs", agent: "codex", state: "live", status: "blocked", staff: "be-dev", title: "Backend developer", model: null, doing: "Reviewing fe-dev's sidebar branch", reports_to: "m1", report_source: "label" },
    { address: "m2", kind: "staff", parent: "m1", present: true, cycle: false, alias: null, name: "fe-dev-sidebar", where: "crew-rs", agent: "claude", state: "live", status: "idle", staff: "fe-dev", title: "Frontend developer", model: "claude-opus-5-5", doing: "Sidebar doing line", reports_to: "m3", report_source: "label" },
    { address: "m4", kind: "staff", parent: "m1", present: true, cycle: false, alias: null, name: "fe-dev-old", where: "crew-rs", agent: "claude", state: "live", status: "done", turn: 1, seen_turn: 0, staff: "fe-dev", title: "Frontend developer", model: null, doing: null, reports_to: null, report_source: null },
    // 刚派出去、hc 还没认出 agent 的实例：图上也是「启动中」（同左栏，PLAN §4.8，评审 P1）。
    { address: "m7", kind: "staff", parent: "m1", present: true, cycle: false, alias: null, name: "be-dev-new", where: "crew-rs", agent: "zsh", state: "live", status: null, staff: "be-dev", title: "Backend developer", model: null, doing: null, reports_to: "m1", report_source: "label" },
    // 左栏的第二组（`instances` 的 t12j ← carol）：组头自己空闲、下级在工作——三处都是「等待中」（用户 2026-12-10）。
    { address: "m5", kind: "root", parent: null, present: true, cycle: false, alias: null, name: "t12j", where: "crew-rs", agent: "claude", state: "live", status: "idle", staff: null, title: null, model: null, doing: "Keeping the backend green", reports_to: null, report_source: null },
    { address: "m6", kind: "staff", parent: "m5", present: true, cycle: false, alias: null, name: "carol-crew-rs", where: "crew-rs", agent: "pi", state: "live", status: "working", staff: "carol", title: null, model: null, doing: null, reports_to: "m5", report_source: "label" },
  ],
  others: [],
};

export const config: ConfigView = {
  path: "/home/dev/.crew/config.toml",
  exists: true,
  valid: true,
  error: null,
  servers: [
    { name: "kanzo", command: "kanzo", args: ["mcp"], url: null, exposure: null, tool_exposure: [], env_keys: ["KANZO_TOKEN"], header_keys: [] },
  ],
};

/** 终端打开时先显示的一屏（每个地址一样；之后键入的字符原样回显）。 */
export function greeting(address: string): string {
  return `\x1b[1mmock terminal ${address}\x1b[0m\r\nThis is the mock backend: what you type is echoed back.\r\n$ `;
}
