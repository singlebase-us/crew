// 协作图的纯计算（PLAN §4.16）：把 `/api/flow/graph` 和 `/api/flow/activity` 的响应合成
// `FlowGraph`，并算出状态归一、排序、高亮路径、连线新旧档位。
//
// `FlowGraph` 是数据层（useFlow、FlowPage）和视觉层（view/*）之间唯一的契约：改字段要
// fe-dev 与 ui-designer 都同意，并由 senior-fe 评审。
//
// 这里不 import React、不碰 DOM，也不读时钟（时间由响应的 `generated_ms` 给）：
// `make web-test` 用 `node --test` 直接加载这个文件。从 `web/src/flow/` 以外只能 `import type`。

import { SHAPES, type LayoutName, type Shape } from "./ported/shapes.ts";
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

export type { LayoutName, Shape } from "./ported/shapes.ts";

/** 布局切换的选项（默认「树」），存在 localStorage 的这个键里。 */
export const LAYOUT_KEY = "crew.flow.layout";
export const LAYOUTS: readonly LayoutName[] = ["tree", "stages"];

export function parseLayout(raw: string | null): LayoutName {
  return raw === "stages" ? "stages" : "tree";
}

/**
 * 摆节点：`W`、`H` 是视觉层定的节点尺寸，`room` 是可用宽度。
 * 阶段布局的步骤由消息连线算出；没有连线（第一期）时每队成员排成一列。
 */
export function layoutFlow(graph: FlowGraph, layout: LayoutName, size: { room: number; W: number; H: number }): Shape {
  const nodes = graph.nodes.map((n) => ({ key: n.address, parent: n.parent }));
  const routes = graph.messages.map((m) => ({ from: m.from, to: m.to }));
  return SHAPES[layout](nodes, routes, size);
}
