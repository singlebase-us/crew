// 终端实时目录的读取节奏（看板 #275，PLAN §4.26 WK4-cwd、交互模型 v2 V3）。
//
// 「什么时候问」的规则在 `liveCwd.ts` 的纯函数里（`cwdWanted` / `dueSubmits` / `requestCwd` / `cwdFor`），
// 这里只负责把它们接到 React 上：
//
// - 终端自己报的目录（OSC 633 / OSC 7，`reported`）当场换，不问接口；
// - 一轮之内以终端自报为准：这一轮（回车到回车之间）报过 OSC 时，`/cwd` 的答复一律不用（`replyUseful`）；
// - 焦点换了立刻问一次（刚开出来的 shell 除外，它的起点目录 `remember` 已经知道了）；
// - 用户提交了一行（`submitted`，回车）→ 150 ms 后问一次；问着的时候又来一次就等这次答复回来再问；
//   这次答复还是原来的目录、而且这一轮没报过 OSC（`secondRead`），说明 `hc` 还没跟上，500 ms 后补读一次；
// - 聚焦的那一格每 2 秒、其余每 10 秒问一次（一个 500 ms 的节拍，到点才问）；看不见（停放）的格子不问；
// - 重连上了（`reattached`）：attach 的重绘不重放 OSC，焦点那一格立刻重读一次。
//
// 读失败一律吞掉——标题栏退回 `/api/instances` 里的启动目录，和没有这个接口时一样，不弹错误。

import { useCallback, useEffect, useRef, useState } from "react";

import { api } from "../api/endpoints.ts";
import { useInterval } from "../hooks.ts";
import {
  CWD_TICK_MS,
  LIVE_CWD_MS,
  SECOND_READ_MS,
  SUBMIT_DEBOUNCE_MS,
  cwdWanted,
  dueSubmits,
  readCwd,
  reportedSinceSubmit,
  replyUseful,
  requestCwd,
  secondRead,
  settleCwd,
  withCwd,
  withoutCwd,
  type CwdDir,
} from "./liveCwd.ts";

export interface LiveCwd {
  /** 读到的实时目录（`cwdFor` 查表）。 */
  dirs: readonly CwdDir[];
  /** 开新 shell 前问一次这个终端的目录；读不到给 `null`，调用方退回启动目录。 */
  read: (address: string) => Promise<string | null>;
  /** 已经知道一个地址的目录（`POST /api/terminals` 的回复就带着起点目录）：记下来，别再多问一次。 */
  remember: (address: string, cwd: string) => void;
  /** 终端自己报了目录（OSC 633 / OSC 7）：当场换标题栏，不问接口。 */
  reported: (address: string, cwd: string) => void;
  /** 用户提交了一行（回车）：150 ms 后读一次。 */
  submitted: (address: string) => void;
  /** 重连上了：attach 的重绘不重放 OSC，焦点那一格要重读一次。 */
  reattached: (address: string) => void;
}

/**
 * `visible` 是当前标签页里看得见的终端（停放的标签页不算：它们的标题栏没人看，读了也是白起 `hc` 进程），
 * `open` 是工作区里全部终端（只用来在格子关掉时清表：停放的格子切回来还要接着用 `asked` / `reportedAt`），
 * `focused` 是聚焦的那一格（没有终端时 `null`）。同一个地址在飞的时候不重复问；`asked` 记最后一次发问的时间，
 * 轮询按它算「到点没」。
 */
export function useLiveCwd(visible: readonly string[], open: readonly string[], focused: string | null): LiveCwd {
  const [dirs, setDirs] = useState<readonly CwdDir[]>([]);
  const asked = useRef(new Map<string, number>());
  const inFlight = useRef(new Set<string>());
  // 读还在路上时又来了一次（回车 / 重连）：这次答复回来后要再问一次，否则 `cd` 会被吞掉。
  const again = useRef(new Set<string>());
  // 每个地址最后一次回车的时刻（`dueSubmits` 用）。
  const submits = useRef(new Map<string, number>());
  const submitTimer = useRef<number | null>(null);
  const lastFocus = useRef<string | null>(null);
  // 刚由 `POST /api/terminals` 的回复告知目录的地址：焦点落到它身上时不必再问一次（那个目录就是刚刚的起点）。
  const fresh = useRef(new Set<string>());
  // 每个地址最后一次「终端自己报目录」的时刻：这一轮报过目录时读的答复可能比它旧（`replyUseful`），丢掉。
  // OSC 与轮询同时在跑，只靠「谁先回来」判先后会闪回旧目录。
  const reportedAt = useRef(new Map<string, number>());
  // 回车后的补读定时器（每个地址最多一个）。
  const secondTimers = useRef(new Map<string, number>());
  // 上一次哪些格子看得见：刚变成看得见的格子要读一次（停放期间它没被读过，标题栏可能已经过时）。
  const showing = useRef(new Set<string>());
  // 当前显示的目录：答复回来时要用它判断「这次读到的是不是还是原来那个」（`secondRead`）。
  const dirsRef = useRef<readonly CwdDir[]>([]);

  const apply = useCallback((entry: CwdDir): void => {
    const next = withCwd(dirsRef.current, entry);
    if (next === dirsRef.current) return;
    dirsRef.current = next;
    setDirs(next);
  }, []);

  const forget = useCallback((address: string): void => {
    const next = withoutCwd(dirsRef.current, address);
    if (next === dirsRef.current) return;
    dirsRef.current = next;
    setDirs(next);
  }, []);

  // `ask` 在答复回来时可能要再调自己一次（`again`），用 ref 免得 `useCallback` 里引用到自己。
  const askRef = useRef<(address: string, afterSubmit?: boolean) => void>(() => {});

  /** `afterSubmit` 为真表示这次读是回车触发的（可能要补读一次）。 */
  const ask = useCallback((address: string, afterSubmit: boolean = false): void => {
    if (!requestCwd(inFlight.current, again.current, address)) return;
    const issuedAt = Date.now();
    asked.current.set(address, issuedAt);    api.terminal.cwd(address).then(
      (reply) => {
        // 这一轮回车之后终端报过目录：报告的目录比答复准（ssh 时答复读的是本地目录），别把标题栏拉回去。
        const submitAt = submits.current.get(address);
        if (!replyUseful(submitAt, reportedAt.current.get(address) ?? 0)) return;
        const entry = readCwd(reply.data);
        const shown = dirsRef.current.find((item) => item.address === address)?.cwd ?? null;
        const changed = shown !== entry.cwd;
        apply(entry);
        // 回车后 150 ms 那次读多半太早（`hc` 要 0.25–0.46 秒才认得新目录）：这一轮没报过、读回来也没变，
        // 500 ms 后再读一次（落在回车后约 0.65 秒）。`afterSubmit` 只传一层，补读自己不会再补。
        if (afterSubmit && secondRead(reportedSinceSubmit(submitAt, reportedAt.current.get(address) ?? 0), changed)) {
          const timer = window.setTimeout(() => {
            secondTimers.current.delete(address);
            askRef.current(address);
          }, SECOND_READ_MS);
          secondTimers.current.set(address, timer);
        }
      },
      // 404 / 409 / 502 / 断网：目录只是锦上添花，静默退回启动目录（忘掉读到过的，别显示一个过时的目录）。
      () => forget(address),
    ).finally(() => {
      // 在飞期间又回车了一次：现在再问，拿到的是回车之后的目录。
      if (settleCwd(inFlight.current, again.current, address)) askRef.current(address, afterSubmit);
    });
  }, [apply, forget]);
  askRef.current = ask;

  /** 到点的回车问一次；还有没到点的就按最早的那个再排一次定时器。 */
  const pumpSubmits = useCallback((): void => {
    submitTimer.current = null;
    const now = Date.now();
    for (const address of dueSubmits(submits.current, asked.current, now)) ask(address, true);
    let wait: number | null = null;
    for (const [address, at] of submits.current) {
      const askedAt = asked.current.get(address);
      if (askedAt !== undefined && askedAt >= at) continue;
      const left = at + SUBMIT_DEBOUNCE_MS - now;
      wait = wait === null ? left : Math.min(wait, left);
    }
    if (wait !== null && wait > 0) submitTimer.current = window.setTimeout(pumpRef.current, wait);
  }, [ask]);
  const pumpRef = useRef(pumpSubmits);
  pumpRef.current = pumpSubmits;

  useEffect(() => () => {
    if (submitTimer.current !== null) window.clearTimeout(submitTimer.current);
    submitTimer.current = null;
    for (const timer of secondTimers.current.values()) window.clearTimeout(timer);
    secondTimers.current.clear();
  }, []);

  // 焦点换了、或看得见的终端变了：问到点的那些（焦点那一格无论如何都问）。
  useEffect(() => {
    // 关掉的终端从三张表里删掉，否则关掉再开回来的格子会因为「刚问过」而等一个间隔，表也只增不减。
    // 用全部终端（`open`）而不是看得见的那些：停放的格子切回来还得接着用它自己这一轮报没报过 OSC。
    const live = new Set(open);
    if (focused !== null) live.add(focused);
    for (const address of [...submits.current.keys()]) if (!live.has(address)) submits.current.delete(address);
    for (const address of [...asked.current.keys()]) if (!live.has(address)) asked.current.delete(address);
    for (const address of [...reportedAt.current.keys()]) if (!live.has(address)) reportedAt.current.delete(address);
    for (const [address, timer] of [...secondTimers.current]) {
      if (live.has(address)) continue;
      window.clearTimeout(timer);
      secondTimers.current.delete(address);
    }
    // 刚变成看得见的格子：忘掉上次发问的时刻，这一次节拍就会读一次（包括切回停放的标签页时那些
    // 不用重新聚焦的格子）。看图看不看得见看 `visible`，不是 `open`。
    const shown = new Set(visible);
    for (const address of shown) if (!showing.current.has(address)) asked.current.delete(address);
    showing.current = shown;
    const focusChanged = lastFocus.current !== focused;
    lastFocus.current = focused;
    for (const address of cwdWanted(focused, visible, asked.current, Date.now(), LIVE_CWD_MS, focusChanged)) {
      // 刚开出来的 shell：起点目录已经在 `remember` 里，别为了让焦点变化立刻多问一次。
      if (fresh.current.delete(address)) continue;
      ask(address);
    }
  }, [visible, open, focused, ask]);

  // 每 `CWD_TICK_MS` 看一次谁到点：聚焦的那一格 2 秒（`FOCUSED_CWD_MS`）、其余 10 秒（`LIVE_CWD_MS`）。
  // 单一节拍而不是两个定时器：发问时刻会被焦点变化与回车插进来，固定相位会把 2 秒拉成 2–4 秒。
  useInterval(() => {
    for (const address of cwdWanted(focused, visible, asked.current, Date.now())) ask(address);
  }, CWD_TICK_MS);

  const read = useCallback(async (address: string): Promise<string | null> => {
    try {
      const reply = await api.terminal.cwd(address);
      apply(readCwd(reply.data));
      return reply.data.cwd;
    } catch {
      return null;
    }
  }, [apply]);

  const remember = useCallback((address: string, cwd: string): void => {
    asked.current.set(address, Date.now());
    fresh.current.add(address);
    apply({ address, cwd });
  }, [apply]);

  const reported = useCallback((address: string, cwd: string): void => {
    // 终端报的就是真的：当场换，`withCwd` 同目录时返回原对象，不会白白重渲染。记下时刻，让前后在飞的 `/cwd` 答复作废。
    reportedAt.current.set(address, Date.now());
    apply({ address, cwd });
  }, [apply]);

  const submitted = useCallback((address: string): void => {
    submits.current.set(address, Date.now());
    if (submitTimer.current !== null) return;
    submitTimer.current = window.setTimeout(pumpRef.current, SUBMIT_DEBOUNCE_MS);
  }, []);

  const reattached = useCallback(
    (address: string): void => {
      // 重连之后 xterm 是重新画出来的，OSC 不会再报一次：这一次读的时间作废，焦点那一格立刻重读。
      asked.current.delete(address);
      if (address === lastFocus.current) ask(address);
    },
    [ask],
  );

  return { dirs, read, remember, reported, submitted, reattached };
}
