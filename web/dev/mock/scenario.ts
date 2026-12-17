// 演示场景（开发专用）：acme 修一个 rate limiter bug，Commander 派给 be-dev（Claude Code，独立 worktree），
// 做完交给 reviewer（Codex）评审，最后 Commander 验收合并。
//
// 四个阶段按时间循环（`?mockFlow=live`，每 6 秒一阶段，24 秒一轮）；也可以固定某一阶段：
// `?mockFlow=implement|review|accept|done`（`1` 等同 implement）。协作图（`/api/flow/graph`）、左栏
// （`/api/instances`）和终端首屏（`greeting`）都从这一份阶段表取，三处永远一致。
//
// 照真 serve 的约定：mock 只给 hc 原词 `status`、`turn`、`seen_turn`、`work`；「完成 / 空闲」「等待中」和
// 时长由页面自己算（`flow/model.ts`）。只被 `data.ts`、`flow.ts`、`backend.ts` 用；正式构建里没有它。

import type { FlowGraphNode, FlowGraphReply, FlowWork, HcTerminal, Instances, InstanceParent } from "../../src/api/types.ts";

export type Phase = "implement" | "review" | "accept" | "done";

export const ROOT = "/home/dev/acme";
const WORKTREE = `${ROOT}/.crew/worktrees/rate-limiter`;
const WHERE = "acme";
export const LOADED = Date.now();

const PHASE_MS = 6_000;
const CYCLE_MS = PHASE_MS * 4;
const ORDER: Phase[] = ["implement", "review", "accept", "done"];

export interface Scene {
  phase: Phase;
  /** 这一阶段的开始时刻（毫秒），工作计时从这里起算。 */
  start: number;
}

/** `mockFlow` 地址栏开关 → 当前阶段；不是场景开关（或没开）时回 `null`。 */
export function resolve(knob: string | null, now: number): Scene | null {
  if (knob === "live") {
    const t = (now - LOADED) % CYCLE_MS;
    const phase = ORDER[Math.min(ORDER.length - 1, Math.floor(t / PHASE_MS))] ?? "implement";
    return { phase, start: now - (t % PHASE_MS) };
  }
  if (knob === "1" || knob === "implement") return { phase: "implement", start: now };
  if (knob === "review" || knob === "accept" || knob === "done") return { phase: knob, start: now };
  return null;
}

/** 页面当前（按地址栏开关）的阶段；终端首屏用它。 */
export function currentPhase(now = Date.now()): Phase {
  const knob = new URLSearchParams(globalThis.location?.search ?? "").get("mockFlow");
  return resolve(knob, now)?.phase ?? "implement";
}

interface Def {
  address: string;
  name: string;
  agent: string;
  staff: string;
  title: string;
  cwd: string;
  parent: string | null;
  /** hc 原词；`null` = 还没状态（启动中）。 */
  raw: string | null;
  doing: string | null;
  turn: number;
  seen: number;
  /** 本次工作已经累计的时长（毫秒）。 */
  workedMs: number;
  /** 正在工作时，这一段从阶段开始后多久起算（毫秒）；不工作时为 `null`。 */
  sinceOffset: number | null;
}

const QA: Def = {
  address: "m4",
  name: "qa",
  agent: "pi",
  staff: "qa",
  title: "QA engineer",
  cwd: ROOT,
  parent: "m1",
  raw: "idle",
  doing: "Smoke tests green on main",
  turn: 1,
  seen: 1,
  workedMs: 92_000,
  sinceOffset: null,
};

const BE_DONE_DOING = "Reported: fix ready, tests pass";
const REVIEW_DONE_DOING = "Reviewed: PASS, no issues";

/** 每个阶段的四个节点（m1 Commander、m2 be-dev、m3 reviewer、m4 qa）。 */
function defsFor(phase: Phase): Def[] {
  const commander: Def = {
    address: "m1",
    name: "commander",
    agent: "pi",
    staff: "commander",
    title: "Commander",
    cwd: ROOT,
    parent: null,
    raw: "idle",
    doing: "Waiting on be-dev's rate limiter fix",
    turn: 12,
    seen: 12,
    workedMs: 612_000,
    sinceOffset: null,
  };
  const beDev: Def = {
    address: "m2",
    name: "be-dev",
    agent: "claude",
    staff: "be-dev",
    title: "Backend developer",
    cwd: WORKTREE,
    parent: "m1",
    raw: "working",
    doing: "Fixing the rate limiter bug",
    turn: 2,
    seen: 1,
    workedMs: 68_000,
    sinceOffset: 0,
  };
  const reviewer: Def = {
    address: "m3",
    name: "reviewer",
    agent: "codex",
    staff: "reviewer",
    title: "Code reviewer",
    cwd: ROOT,
    parent: "m1",
    raw: "idle",
    doing: "Standing by for review",
    turn: 1,
    seen: 1,
    workedMs: 156_000,
    sinceOffset: null,
  };
  switch (phase) {
    case "implement":
      break;
    case "review":
      commander.doing = "Waiting on reviewer's verdict";
      Object.assign(beDev, { raw: "idle", doing: BE_DONE_DOING, turn: 3, seen: 2, workedMs: 218_000, sinceOffset: null });
      Object.assign(reviewer, { raw: "working", doing: "Reviewing fix/rate-limiter", turn: 2, seen: 1, workedMs: 41_000, sinceOffset: 0 });
      break;
    case "accept":
      Object.assign(commander, { raw: "working", doing: "Accepting be-dev's fix", turn: 13, seen: 12, workedMs: 640_000, sinceOffset: 0 });
      Object.assign(beDev, { raw: "idle", doing: BE_DONE_DOING, turn: 3, seen: 3, workedMs: 218_000, sinceOffset: null });
      Object.assign(reviewer, { raw: "idle", doing: REVIEW_DONE_DOING, turn: 3, seen: 2, workedMs: 96_000, sinceOffset: null });
      break;
    case "done":
      Object.assign(commander, { raw: "idle", doing: "Accepted: rate limiter fix merged", turn: 13, seen: 13, workedMs: 652_000, sinceOffset: null });
      Object.assign(beDev, { raw: "idle", doing: BE_DONE_DOING, turn: 3, seen: 3, workedMs: 218_000, sinceOffset: null });
      Object.assign(reviewer, { raw: "idle", doing: REVIEW_DONE_DOING, turn: 3, seen: 3, workedMs: 96_000, sinceOffset: null });
      break;
  }
  return [commander, beDev, reviewer, { ...QA }];
}

function workOf(d: Def, start: number): FlowWork | null {
  return { worked_ms: d.workedMs, since_ms: d.sinceOffset === null ? null : start + d.sinceOffset };
}

const reportTo = (d: Def) => (d.parent === null ? null : { name: "commander", address: "m1", source: "label" as const });

/** `GET /api/instances` 的回复（左栏）。 */
export function instancesAt(phase: Phase, _start: number): Instances {
  const defs = defsFor(phase);
  const terminals: HcTerminal[] = defs.map((d) => ({
    address: d.address,
    name: d.name,
    staff: d.staff,
    alias: null,
    agent: d.agent,
    status: d.raw,
    state: "live",
    turn: d.turn,
    seen_turn: d.seen,
    where: WHERE,
    cwd: d.cwd,
    parent: d.parent,
    doing: d.doing,
    reports_to: reportTo(d),
    liaisons: [],
  }));
  const root = defs[0] as Def;
  const parent: InstanceParent = {
    address: root.address,
    name: root.name,
    staff: root.staff,
    alias: null,
    agent: root.agent,
    status: root.raw,
    state: "live",
    turn: root.turn,
    seen_turn: root.seen,
    where: WHERE,
    present: true,
    doing: root.doing,
    reports_to: null,
    liaisons: [],
  };
  return {
    terminals,
    tree: [{ parent, children: defs.slice(1).map((d) => ({ address: d.address, children: [] })) }],
    shells: [{ address: "s1", name: "shell-1", agent: null, status: null, state: "live", where: WHERE, cwd: "/home/dev", parent: null }],
  };
}

/** `GET /api/flow/graph` 的回复（协作图）。 */
export function flowAt(phase: Phase, start: number): FlowGraphReply {
  const nodes: FlowGraphNode[] = defsFor(phase).map((d) => ({
    address: d.address,
    kind: d.parent === null ? "root" : "staff",
    parent: d.parent,
    present: true,
    cycle: false,
    name: d.name,
    alias: null,
    where: WHERE,
    agent: d.agent,
    state: "live",
    status: d.raw,
    turn: d.turn,
    seen_turn: d.seen,
    staff: d.staff,
    title: d.title,
    model: d.agent === "claude" ? "claude-opus-5-5" : null,
    doing: d.doing,
    reports_to: d.parent,
    report_source: d.parent === null ? null : "label",
    work: workOf(d, start),
  }));
  return { generated_ms: start, nodes, others: [] };
}

// ---- 终端首屏 ----

const B = "\x1b[1m";
const D = "\x1b[2m";
const R = "\x1b[0m";
const ORANGE = "\x1b[38;2;215;119;87m";
const GREEN = "\x1b[32m";
const BLUE = "\x1b[34m";
const YELLOW = "\x1b[33m";
const GRAY = "\x1b[90m";
const CYAN = "\x1b[36m";

const b = (s: string) => `${B}${s}${R}`;
const d = (s: string) => `${D}${s}${R}`;
const c = (color: string, s: string) => `${color}${s}${R}`;
const lines = (...ls: string[]) => ls.join("\r\n") + "\r\n";

function commanderScreen(phase: Phase): string {
  const head = lines(
    `  ${b("pi")} ${d("v0.52.9 · commander · ~/acme")}`,
    `  ${d("────────────────────────────────────────────")}`,
    "",
    `  ${b("You")}  Fix the rate limiter: requests are rejected`,
    `       right after the window resets.`,
    "",
  );
  if (phase === "implement") {
    return (
      head +
      lines(
        `  ${b("pi")}   Reproduced it in tests/test_rate_limit.py.`,
        `       I'll dispatch the fix to be-dev in its own`,
        `       worktree, then have reviewer review it.`,
        "",
        `  ${c(GRAY, "⚙")} crew brief`,
        `    ${c(GREEN, "●")} commander  ${c(BLUE, "●")} be-dev  ${c(GRAY, "○")} reviewer  ${c(GRAY, "○")} qa`,
        "",
        `  ${c(GRAY, "⚙")} git worktree add -b fix/rate-limiter \\`,
        `      .crew/worktrees/rate-limiter main`,
        `    ${c(GREEN, "✓")} worktree ready at .crew/worktrees/rate-limiter`,
        "",
        `  ${c(GRAY, "⚙")} crew dispatch be-dev \\`,
        `      --cwd .crew/worktrees/rate-limiter \\`,
        `      --task ~/.crew/tasks/rate-limiter.md`,
        `    ${c(GREEN, "✓")} dispatched be-dev · m2 · working`,
        "",
        `  ${c(GRAY, "⚙")} crew dispatch reviewer \\`,
        `      --task ~/.crew/tasks/rate-limiter-review.md`,
        `    ${c(GREEN, "✓")} dispatched reviewer · m3 · idle`,
        "",
        `  ${d("Waiting for be-dev to report…   (esc to interrupt)")}`,
      )
    );
  }
  if (phase === "review") {
    return (
      head +
      lines(
        `  ${c(GRAY, "⚙")} crew brief`,
        `    ${c(YELLOW, "◆")} m2 be-dev      [report waiting]`,
        `    ${c(GRAY, "○")} m3 reviewer    idle`,
        `    ${c(GRAY, "○")} m4 qa          idle`,
        "",
        `  ${c(BLUE, "←")} hc from m2 (be-dev): report ready`,
        `    ~/.crew/reports/rate-limiter.md · ${c(GREEN, "PASS")}`,
        "",
        `  ${c(GRAY, "⚙")} hc send m3 "Review fix/rate-limiter and`,
        `      report to me when done."`,
        `    ${c(GREEN, "✓")} sent to reviewer · m3 · working`,
        "",
        `  ${d("Waiting for reviewer's verdict…   (esc to interrupt)")}`,
      )
    );
  }
  if (phase === "accept") {
    return (
      head +
      lines(
        `  ${c(BLUE, "←")} hc from m3 (reviewer): verdict ${c(GREEN, "PASS")}`,
        `    ~/.crew/reports/rate-limiter-review.md`,
        "",
        `  ${c(GRAY, "⚙")} crew accept m2 --report \\`,
        `      ~/.crew/reports/rate-limiter.md`,
        `    ${c(GREEN, "✓")} PASS · accepted be-dev's report`,
        "",
        `  ${c(GRAY, "⚙")} crew accept m3 --report \\`,
        `      ~/.crew/reports/rate-limiter-review.md`,
        `    ${c(GREEN, "✓")} PASS · accepted reviewer's report`,
        "",
        `  ${d("Merging fix/rate-limiter into main…")}`,
      )
    );
  }
  return (
    head +
    lines(
      `  ${c(GRAY, "⚙")} crew accept m2 --report ~/.crew/reports/rate-limiter.md`,
      `    ${c(GREEN, "✓")} PASS · accepted`,
      `  ${c(GRAY, "⚙")} crew accept m3 --report ~/.crew/reports/rate-limiter-review.md`,
      `    ${c(GREEN, "✓")} PASS · accepted`,
      `  ${c(GRAY, "⚙")} git merge --no-ff fix/rate-limiter`,
      `    ${c(GREEN, "✓")} merged · 2 files changed, 41 insertions(+), 7 deletions(-)`,
      `  ${c(GRAY, "⚙")} git worktree remove .crew/worktrees/rate-limiter`,
      "",
      `  ${b("Done.")} The rate limiter fix is on main, reviewed by`,
      `  reviewer, and all 48 tests pass.`,
      "",
      `  ${d("› ")}`,
    )
  );
}

function beDevScreen(phase: Phase): string {
  const head = lines(
    `  ${c(ORANGE, "✻")} ${b("Welcome to Claude Code")}`,
    `  ${d("cwd: ~/acme/.crew/worktrees/rate-limiter")}`,
    `  ${d("branch: fix/rate-limiter")}`,
    "",
    `  ${c(ORANGE, ">")} Fix the rate limiter: requests are rejected`,
    `    right after the window resets. Report to`,
    `    commander when tests pass.`,
    "",
  );
  if (phase === "implement") {
    return (
      head +
      lines(
        `  ${c(ORANGE, "⏺")} Read(src/acme_api/rate_limit.py)`,
        `    ${c(GRAY, "⎿")}  Read 84 lines`,
        `  ${c(ORANGE, "⏺")} Read(tests/test_rate_limit.py)`,
        `    ${c(GRAY, "⎿")}  Read 61 lines`,
        `  ${c(ORANGE, "⏺")} Update(src/acme_api/rate_limit.py)`,
        `    ${c(GRAY, "⎿")}  Updated with 12 additions and 6 removals`,
        `  ${c(ORANGE, "⏺")} Bash(pytest -q tests/test_rate_limit.py)`,
        `    ${c(GRAY, "⎿")}  ${c(YELLOW, "1 failed")}, 7 passed in 0.41s`,
        `       first request after reset was rejected`,
        "",
        `  ${c(ORANGE, "✻")} Claulding… ${d("(18s · ↓ 2.4k tokens · thinking with medium effort)")}`,
        "",
        `  ${d("bypass permissions on · esc to interrupt")}`,
      )
    );
  }
  return (
    head +
    lines(
      `  ${c(ORANGE, "⏺")} Update(tests/test_rate_limit.py)`,
      `    ${c(GRAY, "⎿")}  Updated with 29 additions and 1 removal`,
      `  ${c(ORANGE, "⏺")} Bash(pytest -q)`,
      `    ${c(GRAY, "⎿")}  ${c(GREEN, "48 passed")} in 2.31s`,
      `  ${c(ORANGE, "⏺")} crew_mem_add ${c(CYAN, "Rate limiter tests use a fake clock")}`,
      `    ${c(GRAY, "⎿")}  saved to be-dev's project memory`,
      `  ${c(ORANGE, "⏺")} Fixed. Window reset reused the old counter, so`,
      `    the first request after a reset was rejected. Reset`,
      `    now clears the bucket and the window start.`,
      `    Report: ~/.crew/reports/rate-limiter.md · ${c(GREEN, "PASS")}`,
      `    Reported to commander (m1).`,
      "",
      `  ${d("bypass permissions on · esc to interrupt · ← 1 agent")}`,
    )
  );
}

function reviewerScreen(phase: Phase): string {
  const head = lines(`  ${b("OpenAI Codex")} ${d("· ~/acme · gpt-5.3-codex")}`, "");
  if (phase === "implement") {
    return (
      head +
      lines(
        `  ${c(ORANGE, ">")} ${b("Ask Codex to do anything")}`,
        "",
        `  ${d("for agents · ? for shortcuts")}`,
        "",
        `  ${d("main · working tree clean")}`,
      )
    );
  }
  const body = [
    `  ${c(ORANGE, ">")} Review fix/rate-limiter. Report to commander.`,
    `  ${c(GREEN, "•")} Explored`,
    `    ${c(GRAY, "└")} Read .crew/reports/rate-limiter.md`,
    `    ${c(GRAY, "└")} Read src/acme_api/rate_limit.py`,
    `    ${c(GRAY, "└")} Read tests/test_rate_limit.py`,
    `  ${c(GREEN, "•")} Ran git diff main..fix/rate-limiter`,
    `    ${c(GRAY, "└")} 2 files changed, 41 insertions(+), 7 deletions(-)`,
    `  ${c(GREEN, "•")} Ran pytest -q`,
    `    ${c(GRAY, "└")} 48 passed in 2.28s`,
  ];
  if (phase === "review") {
    return head + lines(...body, `  ${c(GREEN, "•")} Thinking…`);
  }
  return (
    head +
    lines(
      ...body,
      `  ${c(GREEN, "•")} Reviewed`,
      `    ${c(GRAY, "└")} Window reset clears the bucket; the regression`,
      `      test fails without the fix. No issues found.`,
      `  ${c(GREEN, "•")} Report written to`,
      `    ~/.crew/reports/rate-limiter-review.md`,
      `    ${c(GRAY, "└")} verdict: ${c(GREEN, "PASS")} · sent to commander (m1)`,
    )
  );
}

function qaScreen(): string {
  return lines(
    `  ${b("pi")} ${d("v0.52.9 · qa · ~/acme")}`,
    `  ${d("────────────────────────────────────────────")}`,
    "",
    `  ${c(GRAY, "⚙")} crew brief`,
    `    ${c(YELLOW, "◆")} m1 commander  waiting on be-dev`,
    `    ${c(BLUE, "●")} m2 be-dev     Fixing the rate limiter bug`,
    `    ${c(GRAY, "○")} m3 reviewer   idle`,
    "",
    `  ${c(GRAY, "⚙")} pytest -m smoke`,
    `    ${c(GREEN, "12 passed")} in 1.84s`,
    "",
    `  Smoke tests green on main. Standing by.`,
    "",
    `  ${d("› ")}`,
  );
}

/** 终端首屏（按地址 + 当前阶段）。`address` 认不出时给一行通用的 shell 提示。 */
export function screenAt(address: string, phase: Phase): string {
  switch (address) {
    case "m1":
      return commanderScreen(phase);
    case "m2":
      return beDevScreen(phase);
    case "m3":
      return reviewerScreen(phase);
    case "m4":
      return qaScreen();
    default:
      return lines(`  ${d("~/acme")}`, `  ${b("$")} `);
  }
}
