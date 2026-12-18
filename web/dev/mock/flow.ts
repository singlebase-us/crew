// 协作图压力测试的 mock 场景（开发专用）：地址栏 `?mockFlow=10|30|idle30` 换掉 `/api/flow/graph` 的回复。
//
// - `mockFlow=10` / `mockFlow=30`：10 / 30 个节点，约三分之一在工作（测 CPU）；`mockFlow=idle30`：30 个都不在工作。
//
// 演示场景（acme 修 rate limiter）在 `scenario.ts`：`?mockFlow=1|implement|review|accept|done|live`。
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
    where: "acme",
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

const AGENTS = ["claude", "codex", "pi"];

/** `n` 个节点：一个 Commander，下面三层；`working` 为真时约三分之一在工作。 */
function many(n: number, working: boolean, _now: number): Def[] {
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

/** `mockFlow` 打开时的压力测试回复；不是 10 / 30 / idle30 时为 `null`。 */
export function mockFlowReply(knob: string | null, now: number): FlowGraphReply | null {
  const defs = knob === "10" ? many(10, true, now) : knob === "30" ? many(30, true, now) : knob === "idle30" ? many(30, false, now) : null;
  if (defs === null) return null;
  return { generated_ms: now, nodes: defs.map(node), others: [] };
}
