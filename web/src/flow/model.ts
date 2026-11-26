// 协作图的纯计算（PLAN §4.16）：把 `/api/flow/graph` 和 `/api/flow/activity` 的响应合成
// `FlowGraph`，并算出状态归一、排序、高亮路径、连线新旧档位。
//
// `FlowGraph` 是数据层（useFlow、FlowPage）和视觉层（view/*）之间唯一的契约：改字段要
// fe-dev 与 ui-designer 都同意，并由 senior-fe 评审。
//
// 这里不 import React、`@xyflow/react`，不碰 DOM，也不读时钟（时间由响应的 `generated_ms` 给）：
// `make web-test` 用 `node --test` 直接加载这个文件。从 `web/src/flow/` 以外只能 `import type`；
// 布局用 `@dagrejs/dagre`（纯计算），只在 `layoutFlow()` 里调用，换布局库只改这一个函数。

import dagre from "@dagrejs/dagre";
import type {
  FlowActivityItem,
  FlowActivityReply,
  FlowGraphReply,
  FlowParse,
  FlowSessionLocation,
} from "../api/types";

/** 画出来的四种状态。hc 的其他取值和 `null` 都按 idle 画。 */
export type Status = "blocked" | "working" | "done" | "idle";

/** 排序名次：blocked → working → done → idle（同 agent-flow 的 RANK）。 */
export const STATUS_RANK: Record<Status, number> = { blocked: 0, working: 1, done: 2, idle: 3 };

/** 消息连线的新旧：90 秒内 hot、10 分钟内 warm、更早 cold（取自 agent-flow）。 */
export type EdgeAge = "hot" | "warm" | "cold";
export const HOT_MS = 90_000;
export const WARM_MS = 10 * 60_000;

/**
 * `/api/flow/activity` 的状态：
 * - `loading`：还没回来过；
 * - `ok`：有数据；
 * - `disabled`：404，FL2 还没合并——不画连线和日志，图下方显示「消息连线未启用」；
 * - `error`：其他失败——保留上一次的连线（如果有），页面另外显示错误。
 */
export type ActivityState = "loading" | "ok" | "disabled" | "error";

/** 图上的一个节点（crew 实例或组头）。 */
export interface FlowNode {
  address: string;
  kind: "root" | "staff";
  /** 父节点地址；不在图上的父地址也原样保留，布局把它当根。 */
  parent: string | null;
  present: boolean | null;
  cycle: boolean;
  /** hc 终端名。 */
  name: string | null;
  where: string | null;
  agent: string | null;
  state: string | null;
  status: Status;
  /** hc 的原样 status，悬停提示用。 */
  rawStatus: string | null;
  /** 员工名（`kind = staff` 才可能有）；点节点跳 `#staff/<staff>`。 */
  staff: string | null;
  title: string | null;
  /** 显示用的模型：会话里实际在用的优先，其次 profile 配置的。 */
  model: string | null;
  modelSource: "session" | "profile" | null;
  /** 会话定位与解析结果；activity 不可用或这个节点没有记录时为 `null`。 */
  session: { location: FlowSessionLocation; parse: FlowParse } | null;
  /** 在某个 working 节点到它的根的路径上。 */
  lit: boolean;
}

/** 父 → 子的一条边。 */
export interface FlowLink {
  from: string;
  to: string;
  lit: boolean;
}

/** 一条消息连线（FL2）。 */
export interface FlowMessage {
  from: string;
  to: string;
  count: number;
  lastMs: number;
  age: EdgeAge;
  seenBy: "sender" | "receiver";
}

/** 活动日志的一条（FL2），按时间倒序。 */
export interface FlowLogEntry {
  address: string;
  tsMs: number;
  kind: "tool" | "send" | "recv";
  /** `tool` 的工具名。 */
  tool: string | null;
  hint: string | null;
  /** `send` 的目标原文 / `recv` 的来源。 */
  peer: string | null;
  /** `send` 解析后的本机地址；解析不了为 `null`。 */
  peerAddress: string | null;
  /** 连续相同的折叠次数，至少 1。 */
  repeat: number;
}

/** 不进图、列在图下方的终端。 */
export interface FlowOther {
  address: string;
  parent: string;
  kind: "terminal" | "agent_not_crew";
  name: string | null;
  agent: string | null;
  where: string | null;
}

export interface FlowGraph {
  generatedMs: number;
  /** 顺序同 `/api/flow/graph`（hc 树序），轮询之间不因状态变化而换位置。 */
  nodes: FlowNode[];
  links: FlowLink[];
  /** 没有 activity 数据（loading、disabled，或从没成功过）时为空。 */
  messages: FlowMessage[];
  log: FlowLogEntry[];
  /** `null` = 未知（`hc ls --json --all` 失败）。按 agent_not_crew 优先、再按地址排序。 */
  others: FlowOther[] | null;
  activity: ActivityState;
}

export function normalizeStatus(raw: string | null | undefined): Status {
  return raw === "working" || raw === "blocked" || raw === "done" || raw === "idle" ? raw : "idle";
}

/** 按状态名次排序（稳定：同名次保持原顺序）。 */
export function sortByStatus<T extends { status: Status }>(list: readonly T[]): T[] {
  return [...list].sort((a, b) => STATUS_RANK[a.status] - STATUS_RANK[b.status]);
}

export function edgeAge(lastMs: number, nowMs: number): EdgeAge {
  const ago = nowMs - lastMs;
  if (ago <= HOT_MS) return "hot";
  if (ago <= WARM_MS) return "warm";
  return "cold";
}

/**
 * 高亮路径：每个 working 节点到它的根的整条父链（节点和边都算），多个取并集。
 * 返回被点亮的节点地址集合；边 `parent → child` 两端都亮时算亮。
 */
export function litPath(nodes: readonly Pick<FlowNode, "address" | "parent" | "status">[]): Set<string> {
  const byAddress = new Map(nodes.map((n) => [n.address, n]));
  const lit = new Set<string>();
  for (const n of nodes) {
    if (n.status !== "working") continue;
    let at: (typeof nodes)[number] | undefined = n;
    // 环已在后端断开；这里再防一手，免得坏数据把页面卡死。
    while (at !== undefined && !lit.has(at.address)) {
      lit.add(at.address);
      at = at.parent === null ? undefined : byAddress.get(at.parent);
    }
  }
  return lit;
}

function logEntry(item: FlowActivityItem, known: ReadonlySet<string>): FlowLogEntry {
  const base = { address: item.address, tsMs: item.ts_ms, repeat: Math.max(1, item.repeat ?? 1) };
  switch (item.kind) {
    case "tool":
      return { ...base, kind: "tool", tool: item.tool, hint: item.hint, peer: null, peerAddress: null };
    case "send":
      return { ...base, kind: "send", tool: null, hint: null, peer: item.to, peerAddress: item.to_address };
    case "recv":
      return { ...base, kind: "recv", tool: null, hint: null, peer: item.from, peerAddress: known.has(item.from) ? item.from : null };
  }
}

/**
 * 合成 `FlowGraph`。`activity` 为 `null`（还没拿到或 404）时不画连线和日志，
 * 节点的 `session` 为 `null`、模型退回 profile 配置。出错时调用方传上一次成功的响应。
 */
export function buildFlow(
  graph: FlowGraphReply,
  activity: FlowActivityReply | null,
  activityState: ActivityState,
): FlowGraph {
  const sessions = new Map((activity?.sessions ?? []).map((s) => [s.address, s]));
  const nodes: FlowNode[] = graph.nodes.map((n) => {
    const s = sessions.get(n.address);
    const model = s?.model ?? n.model;
    return {
      address: n.address,
      kind: n.kind,
      parent: n.parent,
      present: n.present,
      cycle: n.cycle,
      name: n.name,
      where: n.where,
      agent: n.agent,
      state: n.state,
      status: normalizeStatus(n.status),
      rawStatus: n.status,
      staff: n.kind === "staff" ? n.staff : null,
      title: n.title,
      model,
      modelSource: s?.model ? "session" : n.model ? "profile" : null,
      session: s === undefined ? null : { location: s.session, parse: s.parse },
      lit: false,
    };
  });
  const lit = litPath(nodes);
  for (const n of nodes) n.lit = lit.has(n.address);

  const known = new Set(nodes.map((n) => n.address));
  const links: FlowLink[] = nodes
    .filter((n) => n.parent !== null && known.has(n.parent))
    .map((n) => ({ from: n.parent as string, to: n.address, lit: n.lit && lit.has(n.parent as string) }));

  const now = activity?.generated_ms ?? graph.generated_ms;
  const messages: FlowMessage[] = (activity?.edges ?? [])
    .filter((e) => known.has(e.from) && known.has(e.to))
    .map((e) => ({
      from: e.from,
      to: e.to,
      count: e.count,
      lastMs: e.last_ms,
      age: edgeAge(e.last_ms, now),
      seenBy: e.seen_by,
    }));
  const log = (activity?.activity ?? []).map((item) => logEntry(item, known)).sort((a, b) => b.tsMs - a.tsMs);

  const others =
    graph.others === null
      ? null
      : [...graph.others]
          .sort(
            (a, b) =>
              (a.kind === "agent_not_crew" ? 0 : 1) - (b.kind === "agent_not_crew" ? 0 : 1) ||
              (a.address < b.address ? -1 : a.address > b.address ? 1 : 0),
          )
          .map((o) => ({ address: o.address, parent: o.parent, kind: o.kind, name: o.name, agent: o.agent, where: o.where }));

  return { generatedMs: graph.generated_ms, nodes, links, messages, log, others, activity: activityState };
}

// ---- 布局（dagre）----

export type LayoutName = "tree" | "stages";

/** 布局切换的选项（默认「树」），存在 localStorage 的这个键里。名字沿用 FL1，老用户的选择继续有效。 */
export const LAYOUT_KEY = "crew.flow.layout";
export const LAYOUTS: readonly LayoutName[] = ["tree", "stages"];

export function parseLayout(raw: string | null): LayoutName {
  return raw === "stages" ? "stages" : "tree";
}

/** 阶段布局的泳道：一个团队（根下面的一棵子树）一条，`key` 是团队负责人的地址。 */
export interface Lane {
  key: string;
  x: number;
  y: number;
  w: number;
  h: number;
}

export interface Shape {
  layout: LayoutName;
  /** 节点左上角坐标（整数）；全图左上角是 (0, 0)。 */
  pos: Map<string, { x: number; y: number }>;
  W: number;
  H: number;
  width: number;
  height: number;
  /** 只有阶段布局有。 */
  lanes: Lane[];
  /**
   * 父子线的拐点，键是 `父>子`：从父节点右侧出发，对每个拐点先水平走到它的 `x`、再竖直走到它的 `y`，
   * 最后水平进子节点左侧。拐点只落在列间空隙里；跨多列的边沿 dagre 插的占位点走，占位点不压节点，
   * 所以线不会穿过中间列的节点（阶段布局里消息约束会把子节点推远，最容易出现这种长边）。
   */
  bends: Map<string, Point[]>;
}

export interface Point {
  x: number;
  y: number;
}

/** 列（层）之间的横向空隙：父子线在这里拐弯，消息线的曲线也从这里穿过。 */
export const RANK_GAP = 80;
/** 同一列上下两个节点的空隙。阶段布局要给泳道的内边距留地方，所以大一些。 */
export const NODE_GAP = 14;
export const STAGE_NODE_GAP = 26;
/** 泳道比它包住的节点向外多出的距离；小于 `STAGE_NODE_GAP / 2`，相邻泳道不会重叠。 */
export const LANE_PAD = 8;

/** 节点所属的团队：沿父链往上，停在「父是根」的那个节点。根自己不属于任何团队。 */
function teams(nodes: readonly Pick<FlowNode, "address" | "parent">[]): Map<string, string> {
  const byAddress = new Map(nodes.map((n) => [n.address, n]));
  const isRoot = (n: Pick<FlowNode, "parent">) => n.parent === null || !byAddress.has(n.parent);
  const out = new Map<string, string>();
  for (const n of nodes) {
    if (isRoot(n)) continue;
    let at = n;
    const seen = new Set<string>();
    while (!seen.has(at.address)) {
      seen.add(at.address);
      const up = byAddress.get(at.parent as string);
      if (up === undefined || isRoot(up)) break;
      at = up;
    }
    out.set(n.address, at.address);
  }
  return out;
}

/**
 * 摆节点：从左到右分层（dagre `rankdir: LR`），`W`、`H` 是视觉层定的节点尺寸。
 * - 树：只按父子边排层。
 * - 阶段：每个团队是一个子图（画成泳道）；同一团队内的消息也作为排层约束，收到消息的排在
 *   发送者右边；会让约束成环的消息（回头的消息）不加，不推进列。跨团队、经过根的消息不算步骤：
 *   它们会把整条泳道往右推，泳道就不再从同一列开始。
 * 同样的输入得到同样的输出（dagre 不用随机数，节点和约束按固定顺序加入）。
 */
export function layoutFlow(graph: Pick<FlowGraph, "nodes" | "messages">, layout: LayoutName, size: { W: number; H: number }): Shape {
  const { W, H } = size;
  const staged = layout === "stages";
  const g = new dagre.graphlib.Graph({ compound: staged });
  g.setGraph({ rankdir: "LR", ranksep: RANK_GAP, nodesep: staged ? STAGE_NODE_GAP : NODE_GAP, marginx: 0, marginy: 0 });
  g.setDefaultEdgeLabel(() => ({}));

  const known = new Set(graph.nodes.map((n) => n.address));
  for (const n of graph.nodes) g.setNode(n.address, { width: W, height: H });

  // 约束图的邻接表：加消息约束前查一下会不会成环。
  const next = new Map<string, Set<string>>();
  const link = (from: string, to: string) => {
    g.setEdge(from, to);
    const set = next.get(from) ?? new Set<string>();
    set.add(to);
    next.set(from, set);
  };
  const reaches = (from: string, to: string): boolean => {
    const stack = [from];
    const seen = new Set<string>();
    while (stack.length > 0) {
      const at = stack.pop() as string;
      if (at === to) return true;
      if (seen.has(at)) continue;
      seen.add(at);
      stack.push(...(next.get(at) ?? []));
    }
    return false;
  };
  for (const n of graph.nodes) {
    if (n.parent !== null && known.has(n.parent) && n.parent !== n.address) link(n.parent, n.address);
  }

  const team = staged ? teams(graph.nodes) : new Map<string, string>();
  const teamKeys = [...new Set(team.values())];
  if (staged) {
    for (const key of teamKeys) g.setNode(`lane:${key}`, { width: 0, height: 0 });
    for (const [member, key] of team) g.setParent(member, `lane:${key}`);
    const steps = graph.messages
      .filter((m) => m.from !== m.to && team.has(m.from) && team.get(m.from) === team.get(m.to))
      .map((m) => [m.from, m.to] as const)
      .sort(([a, b], [c, d]) => (a < c ? -1 : a > c ? 1 : b < d ? -1 : b > d ? 1 : 0));
    for (const [from, to] of steps) {
      if (next.get(from)?.has(to) || reaches(to, from)) continue;
      link(from, to);
    }
  }

  dagre.layout(g);

  const raw = new Map<string, { x: number; y: number }>();
  for (const n of graph.nodes) {
    const p = g.node(n.address);
    raw.set(n.address, { x: Math.round((p.x ?? 0) - W / 2), y: Math.round((p.y ?? 0) - H / 2) });
  }
  const lanesRaw: Lane[] = [];
  for (const key of teamKeys) {
    let left = Infinity;
    let top = Infinity;
    let right = -Infinity;
    let bottom = -Infinity;
    for (const [member, k] of team) {
      if (k !== key) continue;
      const p = raw.get(member);
      if (p === undefined) continue;
      left = Math.min(left, p.x);
      top = Math.min(top, p.y);
      right = Math.max(right, p.x + W);
      bottom = Math.max(bottom, p.y + H);
    }
    if (left === Infinity) continue;
    lanesRaw.push({ key, x: left - LANE_PAD, y: top - LANE_PAD, w: right - left + 2 * LANE_PAD, h: bottom - top + 2 * LANE_PAD });
  }

  // 平移到 (0, 0)：泳道比节点多出 LANE_PAD，也要算进去。
  const xs = [...[...raw.values()].map((p) => p.x), ...lanesRaw.map((l) => l.x)];
  const ys = [...[...raw.values()].map((p) => p.y), ...lanesRaw.map((l) => l.y)];
  const dx = xs.length > 0 ? -Math.min(...xs) : 0;
  const dy = ys.length > 0 ? -Math.min(...ys) : 0;
  const pos = new Map([...raw].map(([k, p]) => [k, { x: p.x + dx, y: p.y + dy }]));
  const lanes = lanesRaw.map((l) => ({ ...l, x: l.x + dx, y: l.y + dy }));

  // 边内部的点有两种：落在某一列节点中心上的是 dagre 插的占位点（这一列里给线让出的位置），其余在列间空隙里
  // （dagre 给边标签留的层、泳道边框）。竖直段放在每段连续空隙点的中间那一个，水平段的高度取后面的
  // 占位点（最后一段取子节点中心）。形状不对（占位点前面没有空隙）就不给拐点，画布退回默认的折线。
  const columns = new Set(graph.nodes.map((n) => Math.round(g.node(n.address).x ?? 0)));
  const bends = new Map<string, Point[]>();
  for (const n of graph.nodes) {
    if (n.parent === null || !known.has(n.parent) || n.parent === n.address) continue;
    const inner = g.edge(n.parent, n.address)?.points?.slice(1, -1) ?? [];
    const end = g.node(n.address);
    const out: Point[] = [];
    let gap: { x: number }[] = [];
    let ok = true;
    for (const p of [...inner, { x: Number.NaN, y: end.y ?? 0 }]) {
      if (!Number.isNaN(p.x) && !columns.has(Math.round(p.x))) {
        gap.push(p);
        continue;
      }
      if (gap.length === 0) {
        ok = false;
        break;
      }
      const at = gap[Math.floor((gap.length - 1) / 2)] as { x: number };
      out.push({ x: Math.round(at.x) + dx, y: Math.round(p.y) + dy });
      gap = [];
    }
    if (ok) bends.set(`${n.parent}>${n.address}`, out);
  }
  const width = Math.max(0, ...[...pos.values()].map((p) => p.x + W), ...lanes.map((l) => l.x + l.w));
  const height = Math.max(0, ...[...pos.values()].map((p) => p.y + H), ...lanes.map((l) => l.y + l.h));
  return { layout, pos, W, H, width, height, lanes, bends };
}

/**
 * 父子线经过的顶点（含起止点）：父节点右侧中点 → 拐点 → 子节点左侧中点，相邻两点只差 x 或只差 y。
 * 画布用 `routeThrough` 直接传它量到的端点（连接点和节点边框可能差一两像素）。
 */
export function treeRoute(shape: Pick<Shape, "pos" | "W" | "H" | "bends">, parent: string, child: string): Point[] | null {
  const a = shape.pos.get(parent);
  const b = shape.pos.get(child);
  const bends = shape.bends.get(`${parent}>${child}`);
  if (a === undefined || b === undefined || bends === undefined) return null;
  return routeThrough({ x: a.x + shape.W, y: a.y + shape.H / 2 }, { x: b.x, y: b.y + shape.H / 2 }, bends);
}

export function routeThrough(from: Point, to: Point, bends: readonly Point[]): Point[] {
  const out: Point[] = [from];
  let y = from.y;
  for (const k of bends) {
    out.push({ x: k.x, y });
    y = k.y;
    out.push({ x: k.x, y });
  }
  out.push({ x: to.x, y });
  if (y !== to.y) out.push(to);
  // 去掉零长度段和共线的中间点，画圆角时每个拐角都是真的拐角。
  const pts: Point[] = [];
  for (const p of out) {
    const u = pts[pts.length - 1];
    if (u !== undefined && u.x === p.x && u.y === p.y) continue;
    const v = pts[pts.length - 2];
    if (u !== undefined && v !== undefined && ((v.x === u.x && u.x === p.x) || (v.y === u.y && u.y === p.y))) pts.pop();
    pts.push(p);
  }
  return pts;
}

// ---- 消息线（FL3：默认不画，悬停才画）----

/** 「不画」「悬停时」「全部」。默认「悬停时」。 */
export type MessageMode = "off" | "hover" | "all";
export const MESSAGE_MODE_KEY = "crew.flow.messages";
export const MESSAGE_MODES: readonly MessageMode[] = ["off", "hover", "all"];

export function parseMessageMode(raw: string | null): MessageMode {
  return raw === "off" || raw === "all" ? raw : "hover";
}

// ---- 图下方的停靠栏：活动日志 / 其他终端 ----

/** 停靠栏显示哪一页（默认「活动」）、是否展开（默认收起，只露出最新一条，图是主角）。 */
export type DockTab = "log" | "others";
export const DOCK_TAB_KEY = "crew.flow.dock.tab";
export const DOCK_OPEN_KEY = "crew.flow.dock.open";
export const DOCK_TABS: readonly DockTab[] = ["log", "others"];

export function parseDockTab(raw: string | null): DockTab {
  return raw === "others" ? "others" : "log";
}

export function parseDockOpen(raw: string | null): boolean {
  return raw === "1";
}

/** 线宽按次数取对数：1 次 1px，2 次 1.9px，4 次 2.8px，封顶 4px。 */
export function messageWidth(count: number): number {
  return Math.min(1 + Math.log2(Math.max(1, count)) * 0.9, 4);
}

export interface DrawnMessage extends FlowMessage {
  width: number;
  /** 「全部」模式下有焦点时，不和焦点相连的线变淡。 */
  dim: boolean;
}

const AGE_ORDER: Record<EdgeAge, number> = { cold: 0, warm: 1, hot: 2 };

/**
 * 要画的消息线：`off` 一条不画；`hover` 只画和焦点相连的（没有焦点就不画）；`all` 全画，
 * 有焦点时其余的变淡。按「淡的、旧的先画」排序，新的、和焦点相连的压在上面。
 */
export function messageEdges(flow: Pick<FlowGraph, "messages">, focus: string | null, mode: MessageMode): DrawnMessage[] {
  if (mode === "off") return [];
  const touches = (m: FlowMessage) => focus !== null && (m.from === focus || m.to === focus);
  const picked = mode === "hover" ? flow.messages.filter(touches) : flow.messages;
  return picked
    .map((m) => ({ ...m, width: messageWidth(m.count), dim: mode === "all" && focus !== null && !touches(m) }))
    .sort((a, b) => Number(b.dim) - Number(a.dim) || AGE_ORDER[a.age] - AGE_ORDER[b.age]);
}

/** 焦点和它的一跳邻居：父、子、和它互发过消息的节点。没有焦点返回 `null`（谁都不变淡）。 */
export function neighbours(flow: Pick<FlowGraph, "nodes" | "messages">, focus: string | null): Set<string> | null {
  if (focus === null) return null;
  const out = new Set([focus]);
  const known = new Set(flow.nodes.map((n) => n.address));
  for (const n of flow.nodes) {
    if (n.address === focus && n.parent !== null && known.has(n.parent)) out.add(n.parent);
    if (n.parent === focus) out.add(n.address);
  }
  for (const m of flow.messages) {
    if (m.from === focus) out.add(m.to);
    if (m.to === focus) out.add(m.from);
  }
  return out;
}

export interface MessageSummary {
  dir: "in" | "out";
  peer: string;
  count: number;
  age: EdgeAge;
}

/** 一个节点收发的消息，按次数从多到少：节点的读屏标签和「不画」模式的消息列表用它。 */
export function messagesOf(flow: Pick<FlowGraph, "messages">, address: string): MessageSummary[] {
  const out: MessageSummary[] = [];
  for (const m of flow.messages) {
    if (m.to === address) out.push({ dir: "in", peer: m.from, count: m.count, age: m.age });
    if (m.from === address) out.push({ dir: "out", peer: m.to, count: m.count, age: m.age });
  }
  return out.sort((a, b) => b.count - a.count);
}

// ---- 消息线的几何：曲线与 ×N 胶囊的位置 ----

export type Side = "left" | "right";

/** 三次贝塞尔：`a` 起点，`b` 终点（箭头），两个控制点水平伸出（和 xyflow 的 bezier 边同一种形状）。 */
export interface Curve {
  a: Point;
  c1: Point;
  c2: Point;
  b: Point;
}

/** 控制点伸出的距离：顺着方向走就取一半间距，要折返就按曲率往外鼓。 */
function reach(distance: number, curvature: number): number {
  return distance >= 0 ? 0.5 * distance : curvature * 25 * Math.sqrt(-distance);
}

export function msgCurve(a: Point, aSide: Side, b: Point, bSide: Side, curvature: number): Curve {
  const c1 = aSide === "right" ? { x: a.x + reach(b.x - a.x, curvature), y: a.y } : { x: a.x - reach(a.x - b.x, curvature), y: a.y };
  const c2 = bSide === "right" ? { x: b.x + reach(a.x - b.x, curvature), y: b.y } : { x: b.x - reach(b.x - a.x, curvature), y: b.y };
  return { a, c1, c2, b };
}

export function curveAt(c: Curve, t: number): Point {
  const u = 1 - t;
  const [k0, k1, k2, k3] = [u * u * u, 3 * u * u * t, 3 * u * t * t, t * t * t];
  return { x: k0 * c.a.x + k1 * c.c1.x + k2 * c.c2.x + k3 * c.b.x, y: k0 * c.a.y + k1 * c.c1.y + k2 * c.c2.y + k3 * c.b.y };
}

export function curvePath(c: Curve): string {
  return `M${c.a.x},${c.a.y} C${c.c1.x},${c.c1.y} ${c.c2.x},${c.c2.y} ${c.b.x},${c.b.y}`;
}

/** 矩形，左上角 + 宽高。 */
export interface Box {
  x: number;
  y: number;
  w: number;
  h: number;
}

/** 胶囊沿曲线依次试的位置：先中点，再向两头交替。 */
export const PILL_TRIES: readonly number[] = [0.5, 0.4, 0.6, 0.3, 0.7, 0.22, 0.78, 0.15, 0.85];
/** 胶囊之间至少留的空。 */
const PILL_GAP = 2;

/**
 * 给每条消息线的 ×N 胶囊找位置（胶囊中心）：按传入顺序放（调用方让次数多的先占位），每个都沿自己的曲线
 * 依次试 `PILL_TRIES`，取第一个既不压已放的胶囊、也不压 `obstacles`（节点）的点；都压就取重叠面积最小的点
 * （同样小时靠前的优先，也就是更靠近中点）。
 * 胶囊始终在自己的线上，读者顺着线就能找到它。
 */
export function placePills(items: readonly { key: string; curve: Curve; w: number; h: number }[], obstacles: readonly Box[]): Map<string, Point> {
  const placed: Box[] = [];
  const out = new Map<string, Point>();
  const overlap = (p: Box, q: Box, gap: number) =>
    Math.max(0, Math.min(p.x + p.w, q.x + q.w) + gap - Math.max(p.x, q.x)) * Math.max(0, Math.min(p.y + p.h, q.y + q.h) + gap - Math.max(p.y, q.y));
  for (const it of items) {
    const boxAt = (t: number) => {
      const c = curveAt(it.curve, t);
      return { c, box: { x: c.x - it.w / 2, y: c.y - it.h / 2, w: it.w, h: it.h } };
    };
    const cost = ({ box }: { box: Box }) => placed.reduce((n, q) => n + overlap(box, q, PILL_GAP), 0) + obstacles.reduce((n, q) => n + overlap(box, q, 0), 0);
    let pick = boxAt(PILL_TRIES[0] as number);
    let best = cost(pick);
    for (const t of PILL_TRIES.slice(1)) {
      if (best === 0) break;
      const next = boxAt(t);
      const c = cost(next);
      if (c < best) [pick, best] = [next, c];
    }
    placed.push(pick.box);
    out.set(it.key, { x: Math.round(pick.c.x * 10) / 10, y: Math.round(pick.c.y * 10) / 10 });
  }
  return out;
}

// ---- 全屏（实现在 fullscreen.ts，这里只放可单测的判断）----

/** `off` 不全屏；`api` 由 Fullscreen API 接管（Esc 由浏览器处理）；`fallback` 视口内铺满（Esc 自己接）。 */
export type FullMode = "off" | "api" | "fallback";

interface FullscreenDoc {
  fullscreenEnabled?: boolean;
}

/** 能不能走 Fullscreen API：文档允许（iframe 没给 allowfullscreen 时为 false），元素也有这个方法。 */
export function fullscreenApiUsable(doc: FullscreenDoc, el: object): boolean {
  return doc.fullscreenEnabled === true && typeof (el as { requestFullscreen?: unknown }).requestFullscreen === "function";
}

/** `fullscreenchange` 之后的模式：文档的全屏元素是自己就是 `api`；退出了就回 `off`；其他情况不变。 */
export function nextModeOnChange(current: FullMode, fullscreenElement: unknown, el: unknown): FullMode {
  if (fullscreenElement !== null && fullscreenElement === el) return "api";
  return current === "api" ? "off" : current;
}

export interface Viewport {
  x: number;
  y: number;
  zoom: number;
}

/**
 * 全屏时的视口：整张图放进容器（四周留 `margin`，右侧再让出缩放按钮的 `reserve`），
 * 不放大到超过 `maxZoom`（字不会糊），最小 `minZoom`；放得下的方向居中，放不下的从左上角起。
 * 自己算而不用 React Flow 的 fitView：后者要排队等节点重新初始化，受控节点不变时不会执行。
 */
export function fillViewport(
  box: { w: number; h: number },
  graph: { w: number; h: number },
  { margin, reserve, minZoom, maxZoom }: { margin: number; reserve: number; minZoom: number; maxZoom: number },
): Viewport {
  const availW = Math.max(1, box.w - 2 * margin - reserve);
  const availH = Math.max(1, box.h - 2 * margin);
  const raw = Math.min(availW / Math.max(1, graph.w), availH / Math.max(1, graph.h));
  const zoom = Math.round(Math.max(minZoom, Math.min(maxZoom, raw)) * 1000) / 1000;
  const x = margin + Math.max(0, (availW - graph.w * zoom) / 2);
  const y = margin + Math.max(0, (availH - graph.h * zoom) / 2);
  return { x: Math.round(x), y: Math.round(y), zoom };
}
