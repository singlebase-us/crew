// mock 后端的样例数据（开发专用，见 docs/dev/frontend.md「mock 模式」）。改这里就改界面看到的数据：
// 保存后 vite 热更新会整页重载，mock 后端从这份数据重新开始（写操作只改内存，不落盘）。
//
// 类型来自 `web/src/api/types.ts`：serve 的接口变了，这里 `tsc` 会报错，跟着改。
//
// 场景是 acme 修一个 rate limiter bug（见 `scenario.ts`）：Commander 派给 be-dev（Claude Code，独立
// worktree），be-dev 回报后 reviewer（Codex）评审，最后 Commander 验收合并。`mockFlow` 地址栏开关可切阶段
// （`implement|review|accept|done`，或 `live` 每 6 秒一轮）。

import type { ConfigView, FlowGraphReply, Instances, LintFinding, Meta, MemoryRow, StaffDetail } from "../../src/api/types.ts";
import { currentPhase, flowAt, instancesAt, LOADED, ROOT, screenAt } from "./scenario.ts";

export const meta: Meta = {
  project: { root: ROOT, key: "acme" },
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
    memory_chars: 186,
  },
  {
    name: "be-dev",
    title: "Backend developer",
    agent: "claude",
    model: "claude-opus-5-5",
    effort: "medium",
    scope: "project",
    projects: [ROOT],
    skills: ["test-driven"],
    mcp: ["kanzo"],
    args: [],
    memory_entries: 2,
    memory_chars: 172,
  },
  {
    name: "reviewer",
    title: "Code reviewer",
    agent: "codex",
    model: null,
    effort: "high",
    scope: "project",
    projects: [ROOT],
    skills: ["code-review"],
    mcp: ["kanzo"],
    args: [],
    memory_entries: 1,
    memory_chars: 88,
  },
  {
    name: "qa",
    title: "QA engineer",
    agent: "pi",
    model: null,
    effort: null,
    scope: "project",
    projects: [ROOT],
    skills: [],
    mcp: ["kanzo"],
    args: [],
    memory_entries: 1,
    memory_chars: 62,
  },
];

export const profiles: Record<string, string> = {
  commander: [
    "# commander",
    "",
    "- One-line role: the user's single point of contact.",
    "",
    "## How I work",
    "",
    "- Split the request into small, testable tasks.",
    "- Dispatch each task to the staff member whose profile fits.",
    "- Review every report before accepting it.",
    "",
  ].join("\n"),
  "be-dev": [
    "# be-dev",
    "",
    "- One-line role: backend engineer on acme.",
    "",
    "## Checklist",
    "",
    "- Reproduce the bug in a failing test first.",
    "- Keep the diff small and focused.",
    "- Run pytest -q before reporting back.",
    "",
  ].join("\n"),
  reviewer: [
    "# reviewer",
    "",
    "- One-line role: reviews every change before it reaches main.",
    "",
    "## Checklist",
    "",
    "- Read the full diff, not just the summary.",
    "- Check the tests cover the failure mode.",
    "- Leave a clear verdict: accept or request changes.",
    "",
  ].join("\n"),
  qa: ["# qa", "", "- One-line role: runs the smoke suite before a release.", "", "## Checklist", "", "- Run pytest -m smoke from the repo root.", ""].join("\n"),
};

export const memory: Record<string, MemoryRow[]> = {
  commander: [
    {
      id: "a1b2",
      title: "Reports come back with a verdict, not just a diff",
      text: "Staff report what changed, what they ran, and what is left. Accept or send back.",
      project: ROOT,
      source: "commander, 2026-12-08",
      created: "2026-12-08",
      until: null,
      pinned: true,
      injected: true,
    },
    {
      id: "c3d4",
      title: "One task per dispatch",
      text: "Small dispatches keep the report tree readable and reviews fast.",
      project: null,
      source: null,
      created: "2026-12-02",
      until: null,
      pinned: false,
      injected: true,
    },
  ],
  "be-dev": [
    {
      id: "e5f6",
      title: "Rate limiter tests use a fake clock",
      text: "Advance the clock explicitly; never sleep in tests. tests/test_rate_limit.py has the fixture.",
      project: ROOT,
      source: "be-dev, 2026-12-09",
      created: "2026-12-09",
      until: null,
      pinned: true,
      injected: true,
    },
    {
      id: "a7b8",
      title: "pytest -q must stay under 10s",
      text: "The whole suite is fast; if it slows down, a test is hitting the network.",
      project: null,
      source: null,
      created: "2026-11-27",
      until: null,
      pinned: false,
      injected: true,
    },
  ],
  reviewer: [
    {
      id: "c9d0",
      title: "Check the fix fails without the change",
      text: "A regression test that passes on the old code proves nothing.",
      project: ROOT,
      source: "reviewer, 2026-12-05",
      created: "2026-12-05",
      until: null,
      pinned: false,
      injected: true,
    },
  ],
  qa: [
    {
      id: "e1f2",
      title: "Smoke suite is pytest -m smoke",
      text: "Run it from the repo root before any release.",
      project: null,
      source: null,
      created: "2026-11-30",
      until: null,
      pinned: false,
      injected: true,
    },
  ],
};

export const lint: LintFinding[] = [];

export const instances: Instances = instancesAt("implement", LOADED);

export const flow: FlowGraphReply = flowAt("implement", LOADED);

export const config: ConfigView = {
  path: "/home/dev/.crew/config.toml",
  exists: true,
  valid: true,
  error: null,
  servers: [{ name: "kanzo", command: "kanzo", args: ["mcp"], url: null, exposure: null, tool_exposure: [], env_keys: ["KANZO_TOKEN"], header_keys: [] }],
};

/** 终端打开时先显示的一屏（按地址和当前 `mockFlow` 阶段；之后键入的字符原样回显）。 */
export function greeting(address: string): string {
  return screenAt(address, currentPhase());
}
