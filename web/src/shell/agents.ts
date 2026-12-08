// 员工实例（agent）的终端（PLAN §4.26）：标签页靠这一份决定画机器人还是命令行字形。
//
// 「是不是员工实例」只有一个来源：`/api/instances` 的 `terminals` 里带 `agent` 或 `staff` 的那些
// （服务端按 hc 终端的员工 label 认的）。Commander 也在这里。网页 shell 里前台 `crew run` 期间，
// 同一个地址也在 `terminals` 里（认领中，PLAN §4.8），所以同样按员工处理；agent 退出、label 摘掉后
// 它只剩 `shells` 身份，回到 shell 字形。
//
// 判断写成纯函数，`agents.test.ts` 直接测；视图层只收结果，不 import `shell/`（arch.test.ts 检查）。

import type { HcTerminal } from "../api/types.ts";

const EMPTY: ReadonlySet<string> = new Set<string>();

/**
 * 员工实例终端的地址集合。`null` / 空列表（还没查到实例数据）时是空集合：调用方先画通用终端字形，
 * 数据到了再换，不闪成空白。
 */
export function agentAddresses(terminals: readonly HcTerminal[] | null | undefined): ReadonlySet<string> {
  if (terminals === null || terminals === undefined || terminals.length === 0) return EMPTY;
  const addresses = new Set<string>();
  for (const terminal of terminals) {
    if ((terminal.agent ?? null) !== null || (terminal.staff ?? null) !== null) addresses.add(terminal.address);
  }
  return addresses;
}
