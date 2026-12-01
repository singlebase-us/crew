// 终端此刻的目录（看板 #275，PLAN §4.26 WK4-cwd）：格子标题栏显示它，新开 shell 的起点目录用它。
//
// 数据来自 `GET /api/terminals/<地址>/cwd`，而那个接口每次都要 `hc ls`（网页 shell 还要一次 `hc get`），
// 所以前端不能跟着 3 秒轮询每格都问。这里的纯函数定下「什么时候问」：
//
// - 聚焦的那一格换人（`focused` 变了）→ 立刻问一次，用户刚切过去就能看到对的目录；
// - 其余终端跟着慢轮询（`LIVE_CWD_MS`，10 秒一次，`/api/instances` 刷三轮才轮到一次），标题栏不会长时间停在
//   启动目录上，也不至于把 serve 拖成每格每秒一个请求；
// - 要开新 shell 时由调用方直接问一次（`cwdFor` 只负责给出「现在该用哪个目录」）。
//
// 取不到（404 / 409 / 502 / 网络断）就什么都不做：标题栏继续显示启动目录，不弹错误——目录只是锦上添花。

import type { TerminalCwd } from "../api/types.ts";

/** 除聚焦那一格之外，标题栏的目录多久重读一次。 */
export const LIVE_CWD_MS = 10_000;

/** 一个终端读到的实时目录。`cwd` 是服务端校验过的绝对路径。 */
export interface CwdDir {
  address: string;
  cwd: string;
}

/**
 * 这一轮该问哪些地址：所有开着的终端，加上聚焦的那一格（聚焦的那一格可能还没有地址，比如空工作区）。
 * 刚问过的（离上次不到 `ms`）跳过；`lastAsked` 里没有的第一次都问。
 *
 * `focusChanged` 为真时聚焦的那一格无论如何都问：用户刚切过去，标题栏不能还挂着上一个目录，而它可能几秒前
 * 才被慢轮询读过。其余格子不看焦点，按 `ms` 走。
 */
export function cwdWanted(
  focused: string | null,
  panes: readonly string[],
  lastAsked: ReadonlyMap<string, number>,
  now: number,
  ms: number = LIVE_CWD_MS,
  focusChanged: boolean = false,
): string[] {
  const wanted = new Set(panes);
  if (focused !== null) wanted.add(focused);
  const due: string[] = [];
  for (const address of wanted) {
    const asked = lastAsked.get(address);
    if (asked === undefined || now - asked >= ms || (focusChanged && address === focused)) due.push(address);
  }
  return due;
}

/**
 * 一次读回来的结果：成功就记下来；`source` 为 `launch` 说明服务端回退到了启动目录，与标题栏原来的显示一样，
 * 记下来也无妨（下一次读到时会被 `foreground` 覆盖）。
 */
export function readCwd(reply: TerminalCwd): CwdDir {
  return { address: reply.address, cwd: reply.cwd };
}

/** 记下新目录：同一个地址只留最新的一条，其余按读到的先后排列（渲染时只查表，不看顺序）。 */
export function withCwd(list: readonly CwdDir[], entry: CwdDir): readonly CwdDir[] {
  const at = list.findIndex((item) => item.address === entry.address);
  const old = at < 0 ? undefined : list[at];
  if (old === undefined) return [...list, entry];
  if (old.cwd === entry.cwd) return list;
  const next = list.slice();
  next[at] = entry;
  return next;
}

/** 读失败：把这一条忘掉，标题栏退回 `/api/instances` 的启动目录（与没有这个接口时一样）。 */
export function withoutCwd(list: readonly CwdDir[], address: string): readonly CwdDir[] {
  const next = list.filter((item) => item.address !== address);
  return next.length === list.length ? list : next;
}

/**
 * 标题栏与新 shell 的起点目录：读到的实时目录优先，没读到（还在读 / 读失败）退回 `/api/instances` 里的启动目录。
 * 两者都没有就是 `null`（标题栏不显示目录，新 shell 交给服务端用项目根）。
 */
export function cwdFor(list: readonly CwdDir[], address: string, launch: string | null): string | null {
  return list.find((item) => item.address === address)?.cwd ?? launch;
}
