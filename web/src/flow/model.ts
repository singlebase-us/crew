// 协作图的纯计算（PLAN §4.16）：把 `/api/flow/graph` 的响应合成 `FlowGraph`，并算出状态归一、
// 排序、高亮路径。
//
// `FlowGraph` 是数据层（useFlow、FlowPage）和视觉层（view/*）之间唯一的契约：改字段要
// fe-dev 与 ui-designer 都同意，并由 senior-fe 评审。
//
// 这里不 import React、`@xyflow/react`，不碰 DOM，也不读时钟（时间由响应的 `generated_ms` 给）：
// `make web-test` 用 `node --test` 直接加载这个文件。从 `web/src/flow/` 以外只能 `import type`；
// 布局用 `@dagrejs/dagre`（纯计算），只在 `layoutFlow()` 里调用，换布局库只改这一个函数。

import dagre from "@dagrejs/dagre";
import type { FlowGraphNode, FlowGraphReply, ReportSource } from "../api/types";
import { seenTurnOf, shownStatus } from "../seen.ts";

/** 画出来的五种状态。hc 的其他取值和 `null` 都按 idle 画；`starting` 不是 hc 的词，是前端推出来的（见 `isStarting`）。 */
export type Status = "blocked" | "working" | "done" | "starting" | "idle";

/** 排序名次：blocked → working → done → starting → idle（同 agent-flow 的 RANK，starting 排在 idle 前）。 */
export const STATUS_RANK: Record<Status, number> = { blocked: 0, working: 1, done: 2, starting: 3, idle: 4 };

/** 图上的一个节点（crew 实例或组头）。 */
export interface FlowNode {
  address: string;
  kind: "root" | "staff";
  /**
   * 父节点地址：汇报对象（`reports_to`，PLAN §4.33.3），不是启动者；没有汇报标签时为 `null`（不连线，用户
   * 2026-12-03）。不在图上的父地址也原样保留，布局把它当根。
   */
  parent: string | null;
  /** 汇报对象是怎么找到的；`commander` / `parent` = 标签指向的实例不在了，回退来的。 */
  reportSource: ReportSource | null;
  /** 在干什么（`crew.doing`）。 */
  doing: string | null;
  present: boolean | null;
  cycle: boolean;
  /** hc 终端名。 */
  name: string | null;
  /** 用户起的显示名（`crew.alias` label）；没有改名时是 `null`。 */
  alias: string | null;
  where: string | null;
  agent: string | null;
  state: string | null;
  status: Status;
  /** hc 的原样 status，悬停提示用。 */
  rawStatus: string | null;
  /** 员工名（`kind = staff` 才可能有）；左栏和悬浮提示用它；点节点开的是终端（`#term/<address>`）。 */
  staff: string | null;
  title: string | null;
  /** profile 配置的模型；没写时为 `null`。 */
  model: string | null;
  /** 在某个 working 节点到它的根的路径上。 */
  lit: boolean;
}

/** 汇报对象 → 汇报人的一条边。 */
export interface FlowLink {
  from: string;
  to: string;
  lit: boolean;
}

export interface FlowGraph {
  generatedMs: number;
  /** 顺序同 `/api/flow/graph`（hc 树序），轮询之间不因状态变化而换位置。 */
  nodes: FlowNode[];
  links: FlowLink[];
}

export function normalizeStatus(raw: string | null | undefined): Status {
  // `error`（API 出错、网络中断）和 blocked 一样在等人处理，按 blocked 画（同左栏 `shell/instStatus.ts`）。
  if (raw === "error") return "blocked";
  return raw === "working" || raw === "blocked" || raw === "done" || raw === "idle" ? raw : "idle";
}

/**
 * hc 有没有认出这个节点跑的是 crew 能派的 agent（pi / claude / codex，claude 报的是 `claude-code`）。
 *
 * 与 `widgets/agentIcon.ts::agentIconName` 同一套名字，这里只能重写一遍（原因见 `isStarting`）。
 */
const AGENT_NAMES = ["pi", "claude", "claude-code", "codex"];

export function knownAgent(agent: string | null | undefined): boolean {
  return typeof agent === "string" && AGENT_NAMES.includes(agent.trim().toLowerCase());
}

/**
 * 刚启动、hc 还没认出来的 crew 实例（PLAN §4.8）：终端还在（`state = live`）、hc 没认出 agent、
 * 也没给状态。
 *
 * 判定与左栏 `shell/instStatus.ts::statusIconFor` 相同，这里只能重写一遍：`model.ts` 从 `web/src/flow/`
 * 以外只许 `import type`（本文件要能被 `node --test` 直接加载）。两边一致由 `model.test.ts` 的对照测试盯住。
 * 只认 crew 实例：员工节点，以及带 `crew.staff` 的根节点（没终端名的前台 `crew run`）。hc 认出 agent
 * 之后还没给状态的是「无状态可报」，照实画 idle（评审 P2：不能一直说启动中）。
 */
export function isStarting(
  n: Pick<FlowNode, "kind" | "staff" | "state" | "rawStatus" | "agent">,
): boolean {
  const crew = n.kind === "staff" || n.staff !== null;
  const raw = n.rawStatus;
  return crew && n.state === "live" && !knownAgent(n.agent) && (raw === null || raw === "");
}

/** 按状态名次排序（稳定：同名次保持原顺序）。 */
export function sortByStatus<T extends { status: Status }>(list: readonly T[]): T[] {
  return [...list].sort((a, b) => STATUS_RANK[a.status] - STATUS_RANK[b.status]);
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

/**
 * 节点的父节点：按汇报关系（`reports_to`）。没有这个键的旧 serve 仍按启动关系（`parent`）画，免得升级前
 * 整张图散掉；有这个键而值为 `null` 就是没有汇报标签，不连线。
 */
export function reportParent(n: Pick<FlowGraphNode, "parent" | "reports_to">): string | null {
  return n.reports_to === undefined ? n.parent : n.reports_to;
}

/**
 * 合成 `FlowGraph`。父链、状态归一、亮点都在这里算一次。完成 / 空闲按已读轮次算（PLAN §4.8，同左栏）：
 * `written` 是本页刚写出去、轮询还没带回来的已读轮次（`shell/useSeen.ts`）。
 */
export function buildFlow(graph: FlowGraphReply, written: ReadonlyMap<string, number> = new Map()): FlowGraph {
  const nodes: FlowNode[] = graph.nodes.map((n) => ({
    address: n.address,
    kind: n.kind,
    parent: reportParent(n),
    reportSource: n.report_source ?? null,
    doing: n.doing ?? null,
    present: n.present,
    cycle: n.cycle,
    name: n.name,
    alias: n.alias ?? null,
    where: n.where,
    agent: n.agent,
    state: n.state,
    status: "idle",
    rawStatus: n.status,
    staff: n.staff,
    title: n.title,
    model: n.model,
    lit: false,
  }));
  // 状态要等 `rawStatus` / `state` / `staff` 都落到节点上才能定：`starting` 是三者一起判的。
  // 完成 / 空闲按已读轮次算（PLAN §4.8，同左栏）；「启动中」先判，优先于它。
  nodes.forEach((n, i) => {
    const g = graph.nodes[i];
    const seen = g === undefined ? n.rawStatus : shownStatus(n.rawStatus, g.turn, seenTurnOf(g, written));
    n.status = isStarting(n) ? "starting" : normalizeStatus(seen);
  });
  const lit = litPath(nodes);
  for (const n of nodes) n.lit = lit.has(n.address);

  const known = new Set(nodes.map((n) => n.address));
  const links: FlowLink[] = nodes
    .filter((n) => n.parent !== null && known.has(n.parent))
    .map((n) => ({
      from: n.parent as string,
      to: n.address,
      // 回退来的汇报对象（标签指向的实例已不在）也是当前生效的汇报对象，照常画实线（用户 2026-12-03）。
      lit: n.lit && lit.has(n.parent as string),
    }));

  return { generatedMs: graph.generated_ms, nodes, links };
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
   * 所以线不会穿过中间列的节点。
   */
  bends: Map<string, Point[]>;
}

export interface Point {
  x: number;
  y: number;
}

/** 列（层）之间的横向空隙：父子线在这里拐弯。 */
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
 * - 阶段：每个团队是一个子图（画成泳道）。
 * 同样的输入得到同样的输出（dagre 不用随机数，节点和约束按固定顺序加入）。
 */
export function layoutFlow(graph: Pick<FlowGraph, "nodes">, layout: LayoutName, size: { W: number; H: number }): Shape {
  const { W, H } = size;
  const staged = layout === "stages";
  const g = new dagre.graphlib.Graph({ compound: staged });
  g.setGraph({ rankdir: "LR", ranksep: RANK_GAP, nodesep: staged ? STAGE_NODE_GAP : NODE_GAP, marginx: 0, marginy: 0 });
  g.setDefaultEdgeLabel(() => ({}));

  const known = new Set(graph.nodes.map((n) => n.address));
  for (const n of graph.nodes) g.setNode(n.address, { width: W, height: H });

  for (const n of graph.nodes) {
    if (n.parent !== null && known.has(n.parent) && n.parent !== n.address) g.setEdge(n.parent, n.address);
  }

  const team = staged ? teams(graph.nodes) : new Map<string, string>();
  const teamKeys = [...new Set(team.values())];
  if (staged) {
    for (const key of teamKeys) g.setNode(`lane:${key}`, { width: 0, height: 0 });
    for (const [member, key] of team) g.setParent(member, `lane:${key}`);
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

// ---- 铺满页面（实现在 fullscreen.ts，这里只放视口计算）----

export interface Viewport {
  x: number;
  y: number;
  zoom: number;
}

/**
 * 铺满页面时的视口：整张图放进容器（四周留 `margin`，右侧再让出缩放按钮的 `reserve`），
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
