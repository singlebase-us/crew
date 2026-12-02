// 终端此刻的目录（看板 #275，PLAN §4.26 WK4-cwd）：格子标题栏显示它，新开 shell 的起点目录用它。
//
// 数据来自两条路：终端自己报的 OSC 633 / OSC 7（交互模型 v2 V3，提示符出现前由 shell integration 写出来），
// 以及 `GET /api/terminals/<地址>/cwd`。后者每次都要 `hc ls`（网页 shell 还要一次 `hc get`），所以前端不能
// 跟着 3 秒轮询每格都问。这里的纯函数定下「什么时候问」：
//
// - 终端报了目录 → 当场换（`withCwd`），不问；
// - 一轮之内以终端自报为准：从一次回车到下一次回车之间，只要这一轮报过 OSC，就问来的答复也可能比它旧（ssh
//   时 `hc` 看到的是本地目录），一律不用（`replyUseful`）；这一轮没报（没装 integration，或 `exec` / `su`
//   换成了不报的 shell）才用答复；
// - 聚焦的那一格换人（`focused` 变了）→ 立刻问一次，用户刚切过去就能看到对的目录；
// - 用户提交了一行（回车）→ 150 ms 后问一次（`SUBMIT_DEBOUNCE_MS`），`cd` 之后标题栏马上跟上；期间连着
//   按回车只问最后一次（`dueSubmits`），问着的时候又来一次就记下来、这次答复回来再问一次（`requestCwd` /
//   `settleCwd`）；
// - 聚焦的那一格每 2 秒（`FOCUSED_CWD_MS`）、其余每 10 秒（`LIVE_CWD_MS`）问一次：终端没装 integration、
//   或程序自己 `chdir` 了不报，也能在一两秒内纠正；
// - 要开新 shell 时由调用方直接问一次（`cwdFor` 只负责给出「现在该用哪个目录」）。
//
// 取不到（404 / 409 / 502 / 网络断）就什么都不做：标题栏继续显示启动目录，不弹错误——目录只是锦上添花。

import type { TerminalCwd } from "../api/types.ts";

/** 除聚焦那一格之外，标题栏的目录多久重读一次。 */
export const LIVE_CWD_MS = 10_000;

/** 聚焦的那一格多久重读一次（V3：它最可能是用户正在 `cd` 的那个）。 */
export const FOCUSED_CWD_MS = 2_000;

/**
 * 轮询的节拍：每 `CWD_TICK_MS` 看一次「谁到点了」（`cwdWanted`），到点才问。不用两个各自 2 秒 / 10 秒的定时器，
 * 是因为发问时刻与定时器相位无关（焦点变化、回车都会插进来），固定相位会让「2 秒」实际落在 2–4 秒之间。
 */
export const CWD_TICK_MS = 500;

/** 回车之后等多久再问：一次 `cd` 的提示符出现前可能还有 `;` 连着的命令，等一下再问能少问一次。 */
export const SUBMIT_DEBOUNCE_MS = 150;

/** 一个终端读到的实时目录。`cwd` 是服务端校验过的绝对路径。 */
export interface CwdDir {
  address: string;
  cwd: string;
}

/**
 * 这一轮该问哪些地址：所有开着的终端，加上聚焦的那一格（聚焦的那一格可能还没有地址，比如空工作区）。
 * 刚问过的（离上次不到间隔）跳过；`lastAsked` 里没有的第一次都问。
 *
 * `ms` 是「其余格子」的间隔；聚焦的那一格用 `focusedMs`（默认 `FOCUSED_CWD_MS`，比 `ms` 短）。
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
  focusedMs: number = FOCUSED_CWD_MS,
): string[] {
  const wanted = new Set(panes);
  if (focused !== null) wanted.add(focused);
  const due: string[] = [];
  for (const address of wanted) {
    const asked = lastAsked.get(address);
    const gap = address === focused ? Math.min(ms, focusedMs) : ms;
    if (asked === undefined || now - asked >= gap || (focusChanged && address === focused)) due.push(address);
  }
  return due;
}

/**
 * 到点的回车（去抖之后、还没有被问过的）：`submits` 是每个地址最后一次回车的时刻，`lastAsked` 是最后一次
 * 发问的时刻。同一次 `cd` 里连按几次回车只有最后一个时刻算数，所以一次只问一次；问过之后（`lastAsked`
 * 不早于回车）就不再问。
 */
export function dueSubmits(
  submits: ReadonlyMap<string, number>,
  lastAsked: ReadonlyMap<string, number>,
  now: number,
  debounceMs: number = SUBMIT_DEBOUNCE_MS,
): string[] {
  const due: string[] = [];
  for (const [address, at] of submits) {
    if (now - at < debounceMs) continue;
    const asked = lastAsked.get(address);
    if (asked !== undefined && asked >= at) continue;
    due.push(address);
  }
  return due;
}

/**
 * 要问一次某个地址的目录：没在飞就现在发（返回 `true`，调用方负责在答复后调 `settleCwd`）；在飞就记下
 * 「答复回来还要再问」，返回 `false`。这样回车不会因为一次读还在路上就被吞掉。
 */
export function requestCwd(inFlight: Set<string>, again: Set<string>, address: string): boolean {
  if (inFlight.has(address)) {
    again.add(address);
    return false;
  }
  inFlight.add(address);
  return true;
}

/** 答复回来了：返回要不要立刻再问一次（在飞期间又来了一次回车或聚焦）。 */
export function settleCwd(inFlight: Set<string>, again: Set<string>, address: string): boolean {
  inFlight.delete(address);
  return again.delete(address);
}

/**
 * 回车之后要不要再读一次：第一次读在 150 ms 就发出去了，而 `hc` 要到 0.25–0.46 秒（实测）才认得新的前台目录，
 * 只有装了 integration 的 shell 会自己报 OSC（`reported`）。所以「这一轮回车之后没报过目录」且「这次读回来的
 * 还是原来那个目录」时，补一次读——不然没装 integration 的 shell 要等 2 秒的轮询才更新。最多补一次。
 */
export const SECOND_READ_MS = 500;

/**
 * 这一轮（最近一次回车之后）终端自己报过目录吗。`submitAt` 还没有（这个格子还没按过回车）时为假。
 * 用「这一轮」而不是「这个终端报过没有」：带 integration 的 shell `exec` / `su` 成不报的 shell 之后，
 * 早先那些报告不能说明现在还会报。
 */
export function reportedSinceSubmit(submitAt: number | undefined, reportedAt: number): boolean {
  return submitAt !== undefined && reportedAt > submitAt;
}

/**
 * 回车后的第一次读回来之后，要不要再补一次：`reportedThisTurn` 是「这一轮回车之后终端报过目录」（
 * `reportedSinceSubmit`），`changed` 是「这次读到的和原来显示的不一样」。这一轮报过就不用补（报告比答复准）；
 * 已经变了也不用补；没报又没变，多半是 `hc` 还没跟上（0.25–0.46 秒），补一次就够（补读落在回车后约 0.65 秒）。
 */
export function secondRead(reportedThisTurn: boolean, changed: boolean): boolean {
  return !reportedThisTurn && !changed;
}

/**
 * 一次 `/cwd` 的答复还能不能用：这一轮终端自己报过目录（OSC，立刻且准确）就不用——轮询/回车后的读是从 `hc`
 * 看不到终端 integration 之后的兜底，读的是本地进程的前台目录（ssh 时那就是本地目录），会把标题栏拉回去。
 * 这一轮没报（没装 integration，或换成了不报的 shell）才用答复。
 */
export function replyUseful(submitAt: number | undefined, reportedAt: number): boolean {
  return !reportedSinceSubmit(submitAt, reportedAt);
}

/**
 * 回车触发的读要不要发：员工实例（claude、pi 这类 agent）的终端从不开 shell integration，目录也几乎不变，
 * 每发一条消息回车就是两次白读；它们的标题栏靠 2 秒 / 10 秒的轮询纠正就够。
 */
export function submitReadWanted(isStaffInstance: boolean): boolean {
  return !isStaffInstance;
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
