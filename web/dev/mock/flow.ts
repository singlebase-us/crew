// 协作图改版 demo 的 mock 场景（开发专用，#296）：地址栏 `?mockFlow=…` 换掉 `/api/flow/graph` 的回复。
//
// - `mockFlow=1`：静态的全部情形——Commander 自己空闲但下级在工作（亮着、不计时）、工作中走秒、受阻暂停、
//   完成（未看）显示时长、看过变空闲不显示、出错、启动中、认不出的 agent、放不下的 doing。
// - `mockFlow=live`：同上，再按 30 秒一轮变状态：第 10 秒一个下级做完、一个新实例加入（看边与卡片同一帧切换、节点滑动），
//   第 20 秒新实例离开、受阻的恢复工作（时长接着算）。
// - `mockFlow=10` / `mockFlow=30`：10 / 30 个节点，约三分之一在工作（测 CPU）；`mockFlow=idle30`：30 个都不在工作。
//
// 回复照真 serve 的形状：`status` 是 hc 原词，`turn`、`seen_turn`（#408）、`work`（PLAN §4.38.4）原样给，
// 「完成 / 空闲」「启动中」「等待中」和时长都由页面自己算（`flow/model.ts`），mock 不替它算。
// 只被 `backend.ts` 用；正式构建里没有它（`web/bundle.test.ts` 检查）。

import type { FlowGraphNode, FlowGraphReply, FlowWork } from "../../src/api/types.ts";

const LOADED = Date.now();

interface Def {
  address: string;
  reportsTo: string | null;
  root?: boolean;
  agent: string | null;
  name: string;
  staff: string | null;
  title: string | null;
  doing: string | null;
  /** hc 的原词；`null` = hc 还没给状态（刚启动）。 */
  raw: string | null;
  turn?: number;
  seen?: number | null;
  work: FlowWork | null;
}

function node(d: Def): FlowGraphNode {
  const turn = d.turn ?? 0;
  const seen = d.seen === undefined ? null : d.seen;
  return {
    address: d.address,
    kind: d.root === true ? "root" : "staff",
    parent: d.reportsTo,
    present: true,
    cycle: false,
    alias: null,
    name: d.name,
    where: "crew-rs",
    agent: d.agent,
    state: "live",
    status: d.raw,
    staff: d.staff,
    title: d.title,
    model: null,
    doing: d.doing,
    reports_to: d.reportsTo,
    report_source: d.reportsTo === null ? null : "label",
    work: d.work,
    turn,
    seen_turn: seen,
  };
}

const ago = (s: number, now: number) => now - s * 1000;

/** `mockFlow=1` 的节点；走秒的起点相对页面加载时刻。 */
function demo(): Def[] {
  return [
    // Commander 自己是完成（未看）、下级在工作：显示「等待中」，不计时（用户 2026-12-09）；它自己的 10分40秒 不显示。
    { address: "m0", reportsTo: null, root: true, agent: "pi", name: "commander", staff: "commander", title: "Commander", doing: "Splitting #296 into tasks", raw: "idle", turn: 13, seen: 12, work: { worked_ms: 640_000, since_ms: null } },
    { address: "m1", reportsTo: "m0", agent: "claude", name: "senior-fe-flow-demo", staff: "senior-fe", title: "Senior frontend", doing: "Building the flow demo", raw: "working", turn: 3, work: { worked_ms: 754_000, since_ms: ago(192, LOADED) } },
    { address: "m2", reportsTo: "m0", agent: "codex", name: "fe-dev-flow", staff: "fe-dev", title: "Frontend developer", doing: "Waiting for the user to pick A/B/C", raw: "blocked", turn: 2, work: { worked_ms: 312_000, since_ms: null } },
    // 完成（未看）：hc 是 idle，但 turn 5 > 已读 4。
    { address: "m3", reportsTo: "m0", agent: "claude", name: "tester-flow", staff: "tester", title: "Test engineer", doing: "Checked the flow screenshots", raw: "idle", turn: 5, seen: 4, work: { worked_ms: 1_380_000, since_ms: null } },
    // 看过了：空闲，不显示时长。
    { address: "m4", reportsTo: "m0", agent: "codex", name: "ui-designer-flow", staff: "ui-designer", title: "UI designer", doing: "Drew the A/B/C directions", raw: "idle", turn: 3, seen: 3, work: { worked_ms: 200_000, since_ms: null } },
    { address: "m5", reportsTo: "m1", agent: "claude", name: "verifier-flow", staff: "verifier", title: "Verifier", doing: "API rate limited, gave up", raw: "error", turn: 1, work: { worked_ms: 95_000, since_ms: null } },
    // 从没离开过 working（turn 0），doing 很长：看右端淡出。
    { address: "m6", reportsTo: "m1", agent: "pi", name: "scribe-flow", staff: "scribe", title: "Scribe", doing: "Collecting a screenshot of every scenario for the flow demo report", raw: "working", turn: 0, work: { worked_ms: 0, since_ms: ago(41, LOADED) } },
    // 刚派出去、hc 还没认出 agent（前台是 zsh、没有状态）：启动中，标志按档案里的 agent 画（#417）。
    { address: "m9", reportsTo: "m0", agent: "zsh", name: "be-dev-flow", staff: "be-dev", title: "Backend developer", doing: null, raw: null, turn: 0, work: null },
    // 认不出的 agent、没有已读标签的 done、serve 没看全这次工作（work 为 null）。
    { address: "m7", reportsTo: "m0", agent: "opencode", name: "helper-old", staff: "helper", title: "Helper", doing: null, raw: "done", turn: 4, work: null },
  ];
}

/** `mockFlow=live`：在 `demo` 上按 30 秒一轮改几处。 */
function live(now: number): Def[] {
  const defs = demo();
  const cycle = 30_000;
  const t = (now - LOADED) % cycle;
  const start = now - t;
  const at = (address: string) => defs.find((d) => d.address === address) as Def;
  if (t >= 10_000 && t < 20_000) {
    // 记录员做完（未看）：边与胶囊同一帧换掉；新实例加入，别的节点滑开。
    const scribe = at("m6");
    scribe.raw = "idle";
    scribe.turn = 1;
    scribe.seen = 0;
    scribe.work = { worked_ms: 41_000 + 10_000, since_ms: null };
    scribe.doing = "Screenshots collected";
    defs.push({ address: "m8", reportsTo: "m1", agent: "codex", name: "intern-flow", staff: "intern", title: "Intern", doing: "Measuring CPU with 30 nodes", raw: "working", turn: 0, work: { worked_ms: 0, since_ms: start + 10_000 } });
  } else if (t >= 20_000) {
    // 新实例离开；受阻的恢复工作，时长从受阻前的 5m 12s 接着算。
    const blocked = at("m2");
    blocked.raw = "working";
    blocked.doing = "Picked B, wiring the edges";
    blocked.work = { worked_ms: 312_000, since_ms: start + 20_000 };
  }
  return defs;
}

const AGENTS = ["claude", "codex", "pi"];

/** `n` 个节点：一个 Commander，下面三层；`working` 为真时约三分之一在工作。 */
function many(n: number, working: boolean): Def[] {
  const defs: Def[] = [{ address: "p0", reportsTo: null, root: true, agent: "pi", name: "commander", staff: "commander", title: "Commander", doing: "Watching the team", raw: "idle", turn: 1, seen: 1, work: null }];
  for (let i = 1; i < n; i++) {
    const parent = `p${Math.floor((i - 1) / 3)}`; // 每人带三个
    const busy = working && i % 3 === 1;
    defs.push({
      address: `p${i}`,
      reportsTo: parent,
      agent: AGENTS[i % 3] ?? null,
      name: `member-${i}`,
      staff: `member-${i}`,
      title: `Member ${i}`,
      doing: busy ? `Working on task ${i}` : `Finished task ${i}`,
      raw: busy ? "working" : i % 5 === 0 ? "blocked" : "idle",
      turn: 2,
      seen: i % 2 === 0 ? 2 : 1,
      work: busy ? { worked_ms: i * 7_000, since_ms: ago(i * 3, LOADED) } : { worked_ms: i * 11_000, since_ms: null },
    });
  }
  return defs;
}

/** `mockFlow` 打开时的回复；没开（或值不认识）时为 `null`，用 `data.ts` 的默认图。 */
export function mockFlowReply(knob: string | null, now: number): FlowGraphReply | null {
  const defs =
    knob === "1" ? demo() : knob === "live" ? live(now) : knob === "10" ? many(10, true) : knob === "30" ? many(30, true) : knob === "idle30" ? many(30, false) : null;
  if (defs === null) return null;
  return { generated_ms: now, nodes: defs.map(node), others: [] };
}
