// 「这个终端没了」的轮询判定（PLAN §4.26 交互模型 v2 X4）：停放的标签页里没有实时连接，终端退出了界面
// 不会知道；靠 `/api/instances` 的轮询补上。
//
// 规则只看地址、不看它在哪一组：实例、组头的上级、树节点、网页 shell，只要上一次成功的轮询列过、这一次
// 成功的轮询不再列，就算没了。组头的结构怎么变（`fix/commander-groups` 之后前台 Commander 自当组头，
// 换组时会从 `tree[].parent` 挪到别处），判定都不跟着改。轮询失败什么都不算：读不到不等于不在了。
// 从没被列过的地址（网页刚开出来、`/api/instances` 还没赶上的 shell）也不算。

import type { InstanceNode, Instances } from "../api/types.ts";

/**
 * 一次轮询里列出的全部地址。组头的上级 `present === false`（父终端已经不在了，组还因为下级在而列着）
 * 不算列出；`null`（全量列表拿不到）照列出算，宁可晚移除也不误删。
 */
export function listedAddresses(instances: Instances): Set<string> {
  const listed = new Set<string>();
  const walk = (node: InstanceNode) => {
    listed.add(node.address);
    for (const child of node.children) walk(child);
  };
  for (const terminal of instances.terminals) listed.add(terminal.address);
  for (const group of instances.tree) {
    if (group.parent !== null && group.parent.present !== false) listed.add(group.parent.address);
    for (const node of group.children) walk(node);
  }
  for (const shell of instances.shells ?? []) listed.add(shell.address);
  return listed;
}

/** 还没有任何一次成功的轮询。 */
export const NOTHING_SEEN: ReadonlySet<string> = new Set<string>();

/**
 * 一次轮询之后：`gone` 是上一次列过、这一次不再列的地址（按上一次的顺序）；`seen` 留给下一次比较。
 * `poll` 为 `null` 表示这次轮询失败：什么都不算没了，`seen` 原样留着。
 */
export function afterPoll(
  seen: ReadonlySet<string>,
  poll: Instances | null,
): { seen: ReadonlySet<string>; gone: string[] } {
  if (poll === null) return { seen, gone: [] };
  const listed = listedAddresses(poll);
  return { seen: listed, gone: [...seen].filter((address) => !listed.has(address)) };
}
