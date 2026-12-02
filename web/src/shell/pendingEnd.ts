// 「正在结束」的终端（用户 2026-11-30）：点了「结束」先在界面上把它藏起来，kill 在后台跑。
//
// 为什么要一个集合而不是「等响应再刷新」：`/api/instances` 和 `/api/flow/graph` 每 3 秒轮询
// 一次，结束前发出的响应可能比 kill 的响应后到。只要这些响应里还带着被结束的地址，行 / 节点
// 就会闪回来。所以渲染时把集合里的地址（连同它们的子树、连到它们的边）一律过滤掉，某一侧的
// 界面数据确认不再列出这些地址之后，才把它们从集合里放出来（`useOptimisticEnds`）。
//
// 这里的纯函数只做集合与数据形状的运算，不改入参；没变化时返回原数组，免得轮询白重排。

import type { HcTerminal, InstanceGroup, InstanceNode, Instances } from "../api/types.ts";
import type { FlowGraph } from "../flow/model.ts";

/** 正在结束的地址；空集合是常态。 */
export type PendingEnds = ReadonlySet<string>;

/** 没有正在结束的终端（共享的空集合，别改它）。 */
export const NO_ENDS: PendingEnds = new Set<string>();

/** 开始结束这些地址（`ended` 里的整棵子树）：同一帧就先藏起来。 */
export function beginEnd(pending: PendingEnds, addresses: readonly string[]): PendingEnds {
  const next = new Set(pending);
  for (const address of addresses) next.add(address);
  return next.size === pending.size ? pending : next;
}

/**
 * 要结束 `address`（连带 `ended`，按约定含它自己）时先藏哪些地址；它已经在结束了就返回 `null`，调用方不再发第二次
 * kill——第二次只会得到 409「已结束」，弹一条常驻的错误提示（V2 评审 P3，2026-12-02：左栏点了「退出」、紧接着
 * 又点面板的关闭按钮）。
 */
export function endRequest(pending: PendingEnds, address: string, ended: readonly string[]): readonly string[] | null {
  if (pending.has(address)) return null;
  return ended.includes(address) ? ended : [address, ...ended];
}

/** 结束失败：立刻把这些地址放出来，行 / 节点恢复（错误提示由调用方弹）。 */
export function failedEnd(pending: PendingEnds, addresses: readonly string[]): PendingEnds {
  const next = new Set(pending);
  for (const address of addresses) next.delete(address);
  return next.size === pending.size ? pending : next;
}

/** 界面数据里还在的地址：仍在集合里的留下，其余（已经不在数据里）算结束确认。 */
export function confirmEnds(pending: PendingEnds, shown: ReadonlySet<string>): PendingEnds {
  const next = new Set<string>();
  for (const address of pending) if (shown.has(address)) next.add(address);
  return next.size === pending.size ? pending : next;
}

/**
 * 左栏数据里的全部地址：实例、树节点、组头的上级地址、网页新开的 shell（`shells`）。
 * 少了 shell 这一半，刚点了「结束」的 shell 会被当成「数据里已经不在了」立刻放出来。
 */
export function presentAddresses(instances: Instances): Set<string> {
  const seen = new Set<string>();
  const walk = (node: InstanceNode) => {
    seen.add(node.address);
    for (const child of node.children) walk(child);
  };
  for (const terminal of instances.terminals) seen.add(terminal.address);
  for (const group of instances.tree) {
    if (group.parent !== null) seen.add(group.parent.address);
    for (const node of group.children) walk(node);
  }
  for (const shell of instances.shells ?? []) seen.add(shell.address);
  return seen;
}

/** 协作图节点里的全部地址。 */
export function flowPresent(flow: FlowGraph): Set<string> {
  return new Set(flow.nodes.map((node) => node.address));
}

/**
 * 两侧数据任一还在列出这些地址就算「还在」：两侧都不再列出才算结束。
 * 一侧刷过了、另一侧还没刷时不能提前放出来，否则另一侧会把行 / 节点画回来；反过来，
 * 另一侧挂载着却不列这个地址（协作图里没有终端行）也不能算它结束——并集，§4.8。
 * 某一侧没有数据（协作图页没挂载）时只看有数据的那侧。
 */
export function stillShown(
  instances: ReadonlySet<string> | null,
  flow: ReadonlySet<string> | null,
): Set<string> {
  if (instances === null) return flow === null ? new Set() : new Set(flow);
  if (flow === null) return new Set(instances);
  const seen = new Set(instances);
  for (const address of flow) seen.add(address);
  return seen;
}

/** 左栏的实例行（不含树）：过滤掉正在结束的。 */
export function visibleTerminals(
  terminals: readonly HcTerminal[],
  pending: PendingEnds,
): readonly HcTerminal[] {
  if (pending.size === 0) return terminals;
  const shown = terminals.filter((terminal) => !pending.has(terminal.address));
  return shown.length === terminals.length ? terminals : shown;
}

/**
 * 左栏的实例树：组头的上级地址被结束就整组消失，子树里被结束的节点连子孙一起剪掉。
 * 剪过但仍有孩子时保留组头，计数由 `Instances` 重算。
 */
export function visibleTree(
  tree: readonly InstanceGroup[],
  pending: PendingEnds,
): readonly InstanceGroup[] {
  if (pending.size === 0) return tree;
  // 剪没剪过按「孩子都还是原来的对象」判断：嵌套的节点被剪掉后，上一层的孩子数量没变，
  // 只看数量会把剪过的子树当成没变、丢掉。
  const children = (nodes: readonly InstanceNode[]): InstanceNode[] | null => {
    const shown = nodes.flatMap((child) => {
      const kept = walk(child);
      return kept === null ? [] : [kept];
    });
    return shown.length === nodes.length && shown.every((node, at) => node === nodes[at])
      ? null
      : shown;
  };
  const walk = (node: InstanceNode): InstanceNode | null => {
    if (pending.has(node.address)) return null;
    const kept = children(node.children);
    return kept === null ? node : { ...node, children: kept };
  };
  const groups = tree.flatMap((group) => {
    if (group.parent !== null && pending.has(group.parent.address)) return [];
    const kept = children(group.children);
    return kept === null ? [group] : [{ ...group, children: kept }];
  });
  return groups.length === tree.length && groups.every((group, at) => group === tree[at])
    ? tree
    : groups;
}

/** 协作图：节点、连到这些节点的边、停靠栏里的其他终端都过滤掉。 */
export function visibleFlow(flow: FlowGraph, pending: PendingEnds): FlowGraph {
  if (pending.size === 0) return flow;
  const nodes = flow.nodes.filter((node) => !pending.has(node.address));
  const links = flow.links.filter(
    (link) => !pending.has(link.from) && !pending.has(link.to),
  );
  const others = flow.others === null
    ? null
    : flow.others.filter((other) => !pending.has(other.address));
  const same = nodes.length === flow.nodes.length
    && links.length === flow.links.length
    && (others === null || (flow.others !== null && others.length === flow.others.length));
  return same ? flow : { ...flow, nodes, links, others };
}
