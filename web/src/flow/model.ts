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
import { toLocalWork, type Work } from "./workTime.ts";
import { radialLayout } from "./layouts.ts";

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
  /** 在某个 working 节点到它的根的路径上（含刚离开 working、还在 `holdLit` 滞留期里的）。 */
  lit: boolean;
  /**
   * hc 的状态词过了已读轮次之后的样子（`seen.ts::shownStatus`，左栏同一个）：未看的完成是 `done`、看过是 `idle`，
   * `error` 原样保留（`status` 把它归成 blocked）。工作时长按它显示（PLAN §4.38.5）。
   */
  shown: string | null;
  /** 这次工作的时长记录（PLAN §4.38），时间已换到本机的钟；没有时为 `null`（旧 serve 没有这个键也是）。 */
  work: Work | null;
  /**
   * 自己不在工作（空闲 / 完成），但下面有人在工作（含滞留期里的）：节点显示「等待中」、不显示时长
   * （用户 2026-12-09；等待不计时，时长只按自己的真实状态）。受阻、出错的照旧显示受阻。
   */
  waiting: boolean;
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
 * `written` 是本页刚写出去、轮询还没带回来的已读轮次（`shell/useSeen.ts`）。`receivedMs` 是收到回复时本机的
 * `Date.now()`，用来把 serve 的钟换到本机（`toLocalWork`，PLAN §4.38.5）；不给时当两边的钟一致。
 */
export function buildFlow(
  graph: FlowGraphReply,
  written: ReadonlyMap<string, number> = new Map(),
  receivedMs: number = graph.generated_ms,
): FlowGraph {
  const offset = graph.generated_ms - receivedMs;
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
    shown: n.status,
    work: toLocalWork(n.work, offset),
    waiting: false,
  }));
  // 状态要等 `rawStatus` / `state` / `staff` 都落到节点上才能定：`starting` 是三者一起判的。
  // 完成 / 空闲按已读轮次算（PLAN §4.8，同左栏）；「启动中」先判，优先于它。
  nodes.forEach((n, i) => {
    const g = graph.nodes[i];
    const seen = g === undefined ? n.rawStatus : shownStatus(n.rawStatus, g.turn, seenTurnOf(g, written));
    n.shown = seen ?? null;
    n.status = isStarting(n) ? "starting" : normalizeStatus(seen);
  });
  return { generatedMs: graph.generated_ms, nodes, links: lightUp(nodes, new Set()) };
}

/** 按「在工作」的节点集合点亮父链，并连出父子边。`held` 是滞留期里当作仍在工作的节点（`holdLit`）。 */
function lightUp(nodes: FlowNode[], held: ReadonlySet<string>): FlowLink[] {
  const lit = litPath(nodes.map((n) => ({ ...n, status: held.has(n.address) ? "working" : n.status })));
  for (const n of nodes) n.lit = lit.has(n.address);
  // 等待：父链上真在干活（working）的人的祖先，自己是空闲 / 完成的。滞留只管边与描边（`lit`），不延长
  // 等待（评审 P2-1）：下级一停，上级就照自己的状态显示，和左栏 `statusIconWithReports` 同一结论。
  const byAddress = new Map(nodes.map((n) => [n.address, n]));
  const above = new Set<string>();
  for (const n of nodes) {
    if (n.status !== "working") continue;
    let up = n.parent === null ? undefined : byAddress.get(n.parent);
    while (up !== undefined && !above.has(up.address) && up.address !== n.address) {
      above.add(up.address);
      up = up.parent === null ? undefined : byAddress.get(up.parent);
    }
  }
  for (const n of nodes) n.waiting = above.has(n.address) && (n.status === "idle" || n.status === "done");

  const known = new Set(nodes.map((n) => n.address));
  return nodes
    .filter((n) => n.parent !== null && known.has(n.parent))
    .map((n) => ({
      from: n.parent as string,
      to: n.address,
      // 回退来的汇报对象（标签指向的实例已不在）也是当前生效的汇报对象，照常画实线（用户 2026-12-03）。
      lit: n.lit && lit.has(n.parent as string),
    }));
}

/**
 * 工作链路的滞留（借 magpie 路由页的 LINGER）：节点离开 working 后，它的链路再亮 `holdMs`，免得一轮刚结束、
 * 下一轮马上开始时边一灭一亮。只影响 `lit`（边流动、节点描边），节点自己的状态、时长照 hc 原样。
 *
 * `seen` 是上一次调用返回的「地址 → 最后一次看到它 working 的时刻」；返回新的表（只留滞留期内的）。
 * 时间由调用方给（收到回复时本机的钟），不读时钟；同样的输入同样的输出。
 */
export function holdLit(
  flow: FlowGraph,
  seen: ReadonlyMap<string, number>,
  nowMs: number,
  holdMs: number,
): { flow: FlowGraph; seen: Map<string, number> } {
  const next = new Map<string, number>();
  const held = new Set<string>();
  for (const n of flow.nodes) {
    if (n.status === "working") {
      next.set(n.address, nowMs);
      continue;
    }
    const at = seen.get(n.address);
    if (at !== undefined && nowMs - at < holdMs && n.present !== false) {
      next.set(n.address, at);
      held.add(n.address);
    }
  }
  if (held.size === 0) return { flow, seen: next };
  const nodes = flow.nodes.map((n) => ({ ...n }));
  return { flow: { ...flow, nodes, links: lightUp(nodes, held) }, seen: next };
}

// ---- 布局（dagre）----

export type LayoutName = "tree" | "radial";

/**
 * 视图切换的选项（默认「树」），存在 localStorage 的这个键里。「阶段」「有机」已删（用户 2026-12-09），存着它们的
 * 老选择读出来按树。
 */
export const LAYOUT_KEY = "crew.flow.layout";
export const LAYOUTS: readonly LayoutName[] = ["tree", "radial"];

export function parseLayout(raw: string | null): LayoutName {
  return raw === "radial" ? raw : "tree";
}

/**
 * 连线怎么画（用户 2026-12-09 只要曲线）：树是从父节点右侧水平出、进子节点左侧的 S 形（`sCurve`）；环形
 * 没有「列」，按两个盒子的相对位置画（`freeCurve`）。
 */
export type EdgeStyle = "curve" | "free";

export function edgeStyleOf(layout: LayoutName): EdgeStyle {
  return layout === "tree" ? "curve" : "free";
}

/** 拖过的节点：地址 → 左上角（图坐标）。每种布局一份，键是 `pinsKey(layout)`。 */
export type Pins = ReadonlyMap<string, { x: number; y: number }>;

export function pinsKey(layout: LayoutName): string {
  return `crew.flow.pins.${layout}`;
}

/** 读 localStorage 里的位置表；坏数据、不是有限数的项一律丢掉。 */
export function parsePins(raw: string | null): Pins {
  if (raw === null) return new Map();
  try {
    const value: unknown = JSON.parse(raw);
    if (typeof value !== "object" || value === null || Array.isArray(value)) return new Map();
    const out = new Map<string, { x: number; y: number }>();
    for (const [address, p] of Object.entries(value)) {
      if (typeof p !== "object" || p === null) continue;
      const { x, y } = p as { x?: unknown; y?: unknown };
      if (typeof x === "number" && typeof y === "number" && Number.isFinite(x) && Number.isFinite(y)) out.set(address, { x, y });
    }
    return out;
  } catch {
    return new Map();
  }
}

export interface Shape {
  layout: LayoutName;
  /** 节点左上角坐标（整数）；全图左上角是 (0, 0)。 */
  pos: Map<string, { x: number; y: number }>;
  W: number;
  H: number;
  width: number;
  height: number;
}

export interface Point {
  x: number;
  y: number;
}

/** 列（层）之间的横向空隙：父子曲线在这里弯过去。 */
export const RANK_GAP = 80;
/** 同一列上下两个节点的空隙。 */
export const NODE_GAP = 14;

/**
 * 摆节点，`W`、`H` 是视觉层定的节点尺寸。树：从左到右分层（dagre `rankdir: LR`），只按父子边排层；环形见
 * `layouts.ts`。同样的输入得到同样的输出（dagre 不用随机数，节点和约束按固定顺序加入）。
 */
export function layoutFlow(graph: Pick<FlowGraph, "nodes">, layout: LayoutName, size: { W: number; H: number }): Shape {
  const { W, H } = size;
  if (layout !== "tree") {
    const free = radialLayout(graph.nodes, size);
    return { layout, pos: free.pos, W, H, width: free.width, height: free.height };
  }
  const g = new dagre.graphlib.Graph();
  g.setGraph({ rankdir: "LR", ranksep: RANK_GAP, nodesep: NODE_GAP, marginx: 0, marginy: 0 });
  g.setDefaultEdgeLabel(() => ({}));

  const known = new Set(graph.nodes.map((n) => n.address));
  for (const n of graph.nodes) g.setNode(n.address, { width: W, height: H });
  for (const n of graph.nodes) {
    if (n.parent !== null && known.has(n.parent) && n.parent !== n.address) g.setEdge(n.parent, n.address);
  }

  dagre.layout(g);

  const raw = new Map<string, { x: number; y: number }>();
  for (const n of graph.nodes) {
    const p = g.node(n.address);
    raw.set(n.address, { x: Math.round((p.x ?? 0) - W / 2), y: Math.round((p.y ?? 0) - H / 2) });
  }
  // 平移到 (0, 0)。
  const xs = [...raw.values()].map((p) => p.x);
  const ys = [...raw.values()].map((p) => p.y);
  const dx = xs.length > 0 ? -Math.min(...xs) : 0;
  const dy = ys.length > 0 ? -Math.min(...ys) : 0;
  const pos = new Map([...raw].map(([k, p]) => [k, { x: p.x + dx, y: p.y + dy }]));
  const width = Math.max(0, ...[...pos.values()].map((p) => p.x + W));
  const height = Math.max(0, ...[...pos.values()].map((p) => p.y + H));
  return { layout, pos, W, H, width, height };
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

/** 图坐标里的一块矩形（左上角 + 宽高）。 */
export interface Bounds {
  x: number;
  y: number;
  w: number;
  h: number;
}

/**
 * 布局加上拖过的节点之后，整张图占的范围（评审 P1-1）：拖到布局外（负坐标、右下角以外）的节点也算进去，
 * 视口按它铺，记住的位置刷新后不会落到看不见的地方。只算还在图上的地址（`shape.pos` 里有的）。
 */
export function boundsWithPins(shape: Pick<Shape, "pos" | "W" | "H" | "width" | "height">, pins: Pins): Bounds {
  let left = 0;
  let top = 0;
  let right = shape.width;
  let bottom = shape.height;
  for (const [address, p] of pins) {
    if (!shape.pos.has(address)) continue;
    left = Math.min(left, p.x);
    top = Math.min(top, p.y);
    right = Math.max(right, p.x + shape.W);
    bottom = Math.max(bottom, p.y + shape.H);
  }
  return { x: left, y: top, w: right - left, h: bottom - top };
}

/** 把 `bounds` 整块放进容器的视口：同 `fillViewport`，再按 `bounds` 的左上角平移。 */
export function fitBounds(
  box: { w: number; h: number },
  bounds: Bounds,
  opt: { margin: number; reserve: number; minZoom: number; maxZoom: number },
): Viewport {
  const v = fillViewport(box, { w: bounds.w, h: bounds.h }, opt);
  return { x: Math.round(v.x - bounds.x * v.zoom), y: Math.round(v.y - bounds.y * v.zoom), zoom: v.zoom };
}

// ---- 重排的过渡（FLIP）----

/** 同一张图的两次布局之间有没有节点挪了位置（新增、删掉的不算挪）。 */
export function shapeMoved(from: Shape, to: Shape): boolean {
  if (from.layout !== to.layout) return false;
  for (const [address, p] of to.pos) {
    const q = from.pos.get(address);
    if (q !== undefined && (q.x !== p.x || q.y !== p.y)) return true;
  }
  return false;
}

/**
 * 重排途中 `e`（0…1，已缓动）处的布局：两边都有的节点从旧位置插到新位置，新来的直接在新位置，画布尺寸也
 * 插值。结束（`e >= 1`）返回 `to` 本身。
 */
export function glideShape(from: Shape, to: Shape, e: number): Shape {
  if (e >= 1) return to;
  const mix = (a: number, b: number) => Math.round(a + (b - a) * e);
  const pos = new Map<string, { x: number; y: number }>();
  for (const [address, p] of to.pos) {
    const q = from.pos.get(address);
    pos.set(address, q === undefined ? p : { x: mix(q.x, p.x), y: mix(q.y, p.y) });
  }
  return { ...to, pos, width: mix(from.width, to.width), height: mix(from.height, to.height) };
}

// ---- 曲线连线（借 magpie 路由页的 S 形 curve）----

const r1 = (v: number) => Math.round(v * 10) / 10;

/**
 * 树的曲线：从父节点右侧出、进子节点左侧的 S 形三次贝塞尔，两端都水平进出。子节点被拖到父节点
 * 左边时控制点照样往外伸，线绕一个弯，不会穿过端口。
 */
export function sCurve(s: Point, t: Point): string {
  const dx = Math.max(48, Math.abs(t.x - s.x) / 2);
  return `M${r1(s.x)},${r1(s.y)} C${r1(s.x + dx)},${r1(s.y)} ${r1(t.x - dx)},${r1(t.y)} ${r1(t.x)},${r1(t.y)}`;
}

export interface Box {
  x: number;
  y: number;
  w: number;
  h: number;
}

/** 从盒子中心朝 `toward` 的方向出去，与盒子边框的交点。 */
export function boxExit(b: Box, toward: Point): Point {
  const cx = b.x + b.w / 2;
  const cy = b.y + b.h / 2;
  const dx = toward.x - cx;
  const dy = toward.y - cy;
  if (dx === 0 && dy === 0) return { x: cx, y: cy };
  const k = Math.min(dx === 0 ? Infinity : b.w / 2 / Math.abs(dx), dy === 0 ? Infinity : b.h / 2 / Math.abs(dy));
  return { x: cx + dx * k, y: cy + dy * k };
}

/**
 * 环形（以及拖到任意位置的节点）的连线：两个盒子中心连线与各自边框的交点之间，一条略弯的三次曲线
 * （控制点在三分点上、向同一侧偏出线长的 12%），多条线从同一个父节点出去时不会叠成一条。
 */
export function freeCurve(from: Box, to: Box): string {
  const fc = { x: from.x + from.w / 2, y: from.y + from.h / 2 };
  const tc = { x: to.x + to.w / 2, y: to.y + to.h / 2 };
  const s = boxExit(from, tc);
  const t = boxExit(to, fc);
  const dx = t.x - s.x;
  const dy = t.y - s.y;
  const len = Math.hypot(dx, dy) || 1;
  const nx = (-dy / len) * len * 0.12;
  const ny = (dx / len) * len * 0.12;
  const c1 = { x: s.x + dx / 3 + nx, y: s.y + dy / 3 + ny };
  const c2 = { x: s.x + (2 * dx) / 3 + nx, y: s.y + (2 * dy) / 3 + ny };
  return `M${r1(s.x)},${r1(s.y)} C${r1(c1.x)},${r1(c1.y)} ${r1(c2.x)},${r1(c2.y)} ${r1(t.x)},${r1(t.y)}`;
}
