// 在看与已读（PLAN §4.26「在看与已读」、§4.8「完成 / 空闲」；herdr-app `docs/labels.md` 的 `herdr.seen=<turn>`）。
//
// 人真的在看才写已读：窗口可见且在前台、终端画在当前标签页里。停放的标签页不算，左栏的行和协作图的节点
// 也不算（看的是终端本身）。分屏树的格子互不重叠，所以「被盖住」只有停放这一种。
// 同一轮在屏幕上只处理一次：别的客户端「标为未读」之后，一块没人看的屏幕不会立刻把它改回去。
//
// 这里只有纯函数（左栏、面板标题栏、协作图共用，所以放在根目录：`flow/` 与 `shell/` 都能引），
// DOM 与请求在 `shell/useSeen.ts`，本页刚写出去的值在 `seenStore.ts`。

import { leaves } from "./workspace/model/tree.ts";
import type { Workspace } from "./workspace/model/sheets.ts";

/**
 * 完成 / 空闲（PLAN §4.8，herdr-app `docs/labels.md` 的 `herdr.seen=<turn>`）：人看过之后「完成」变「空闲」。
 *
 * `status` 是 hc 的 7501 状态词。working / blocked / error 照旧；其余非空的词在有已读轮次时按
 * `turn > seenTurn` 判完成、否则空闲。没有已读标签（`seenTurn` 为 `null`）照 hc 原值：缺标签不等于 0。
 * 没有 status（不是 agent）原样返回。左栏、面板标题栏、协作图都先过它，所以三处一样。
 */
export function shownStatus(
  status: string | null | undefined,
  turn: number | null | undefined,
  seenTurn: number | null | undefined,
): string | null | undefined {
  if (status === null || status === undefined || status === "") return status;
  if (status === "working" || status === "blocked" || status === "error") return status;
  if (seenTurn === null || seenTurn === undefined) return status;
  return (turn ?? 0) > seenTurn ? "done" : "idle";
}

export interface LookContext {
  /** `document.visibilityState === "visible"`。 */
  visible: boolean;
  /** `document.hasFocus()`：窗口在前台。 */
  focused: boolean;
  workspace: Workspace;
}

/** 此刻人在看的终端地址：窗口在前台时，当前标签页里每个终端格的地址；否则为空。 */
export function lookingAt(ctx: LookContext): Set<string> {
  const out = new Set<string>();
  if (!ctx.visible || !ctx.focused) return out;
  const sheet = ctx.workspace.sheets.find((entry) => entry.id === ctx.workspace.active);
  if (sheet === undefined) return out;
  for (const leaf of leaves(sheet.root)) {
    if (leaf.content.kind === "term") out.add(leaf.content.address);
  }
  return out;
}

/** 判已读要的终端字段（`HcTerminal`、`InstanceParent` 都满足）。 */
export interface SeenTerminal {
  address: string;
  status?: string | null;
  turn?: number | null;
  seen_turn?: number | null;
}

/** 显示用的已读轮次：接口的 `seen_turn` 与本页刚写出去、轮询还没带回来的值取大的。都没有是 `null`。 */
export function seenTurnOf(
  terminal: Pick<SeenTerminal, "address" | "seen_turn">,
  written: ReadonlyMap<string, number>,
): number | null {
  const label = terminal.seen_turn ?? null;
  const mine = written.get(terminal.address) ?? null;
  if (label === null) return mine;
  if (mine === null) return label;
  return Math.max(label, mine);
}

export interface SeenPlan {
  /** 新的「本轮已处理」表：只留还在看的地址。 */
  looked: Map<string, number>;
  /** 要发 `POST /api/terminals/<地址>/seen` 的。 */
  writes: { address: string; turn: number }[];
}

/**
 * 这一刻要写哪些已读。只看有 `status` 的终端（agent）；每个在看的地址这一轮只处理一次（`looked`）；
 * 已读轮次（含本页刚写的）已经到这一轮的不写。缺标签时也写：别处起的终端由此加入约定。
 */
export function seenWrites(
  looking: ReadonlySet<string>,
  terminals: readonly SeenTerminal[],
  looked: ReadonlyMap<string, number>,
  written: ReadonlyMap<string, number>,
): SeenPlan {
  const next = new Map<string, number>();
  for (const [address, turn] of looked) if (looking.has(address)) next.set(address, turn);
  const writes: { address: string; turn: number }[] = [];
  for (const terminal of terminals) {
    if (!looking.has(terminal.address)) continue;
    if (terminal.status === null || terminal.status === undefined || terminal.status === "") continue;
    const turn = terminal.turn ?? 0;
    if (next.get(terminal.address) === turn) continue;
    next.set(terminal.address, turn);
    const seen = seenTurnOf(terminal, written);
    if (seen !== null && seen >= turn) continue;
    writes.push({ address: terminal.address, turn });
  }
  return { looked: next, writes };
}

/** 轮询结果到了：接口已带回不小于本页所写值的、地址已不在的，从 `written` 里删掉。没变时返回原表。 */
export function settleWritten(
  written: ReadonlyMap<string, number>,
  terminals: readonly SeenTerminal[],
): ReadonlyMap<string, number> {
  if (written.size === 0) return written;
  const byAddress = new Map(terminals.map((terminal) => [terminal.address, terminal]));
  const next = new Map<string, number>();
  for (const [address, turn] of written) {
    const terminal = byAddress.get(address);
    if (terminal === undefined) continue;
    if (terminal.seen_turn !== null && terminal.seen_turn !== undefined && terminal.seen_turn >= turn) continue;
    next.set(address, turn);
  }
  return next.size === written.size ? written : next;
}
