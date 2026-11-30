// 「xterm 归格子」的登记（PLAN §4.26）：格子（面板 id）→ 现在拿着这个格子 xterm 的会话。纯函数，
// `TermSessions` 照着它走，单测在 `slots.test.ts`。
//
// 要守住的一条（WK2 阶段 A 架构评审 A3）：会话换了格子以后，旧格子的登记不能还指着它。否则同一次
// 提交里另一个会话挂进旧格子时，会从这个已经搬走、还在用的会话手里拿走 xterm，并断开它的连接。

export interface Slotted {
  slot: string;
}

/** 会话换到格子 `to`：旧格子的登记如果还指着它，删掉。 */
export function moveSlot<S extends Slotted>(slots: Map<string, S>, session: S, to: string): void {
  if (session.slot === to) return;
  if (slots.get(session.slot) === session) slots.delete(session.slot);
  session.slot = to;
}

/**
 * 能把 xterm 交给 `session` 的会话：登记在 `session` 所在的格子里、不是它自己、而且它现在确实还在这个
 * 格子里（登记过期了也不交）。没有时为 `null`，`session` 新建 xterm。
 */
export function donorFor<S extends Slotted>(slots: ReadonlyMap<string, S>, session: S): S | null {
  const holder = slots.get(session.slot);
  if (holder === undefined || holder === session || holder.slot !== session.slot) return null;
  return holder;
}

/** `session` 挂进了它的格子：登记成这个格子的主人。 */
export function occupy<S extends Slotted>(slots: Map<string, S>, session: S): void {
  slots.set(session.slot, session);
}

/** `session` 结束了：它还登记着的格子腾出来。 */
export function vacate<S extends Slotted>(slots: Map<string, S>, session: S): void {
  if (slots.get(session.slot) === session) slots.delete(session.slot);
}
