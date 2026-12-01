// 终端实时目录的读取节奏（看板 #275，PLAN §4.26 WK4-cwd）。
//
// 「什么时候问」的规则在 `liveCwd.ts` 的纯函数里（`cwdWanted` / `cwdFor`），这里只负责把它们接到 React 上：
// 焦点换了立刻问一次，其余终端跟着慢轮询；要开新 shell 时由 `read` 直接问一次。读失败一律吞掉——
// 标题栏退回 `/api/instances` 里的启动目录，和没有这个接口时一样，不弹错误。

import { useCallback, useEffect, useRef, useState } from "react";

import { api } from "../api/endpoints.ts";
import { useInterval } from "../hooks.ts";
import { LIVE_CWD_MS, cwdWanted, readCwd, withCwd, withoutCwd, type CwdDir } from "./liveCwd.ts";

export interface LiveCwd {
  /** 读到的实时目录（`cwdFor` 查表）。 */
  dirs: readonly CwdDir[];
  /** 开新 shell 前问一次这个终端的目录；读不到给 `null`，调用方退回启动目录。 */
  read: (address: string) => Promise<string | null>;
  /** 已经知道一个地址的目录（`POST /api/terminals` 的回复就带着起点目录）：记下来，别再多问一次。 */
  remember: (address: string, cwd: string) => void;
}

/**
 * `addresses` 是工作区里开着的终端，`focused` 是聚焦的那一格（没有终端时 `null`）。
 * 同一个地址在飞的时候不重复问；`asked` 记最后一次发问的时间，慢轮询按它算「到点没」。
 */
export function useLiveCwd(addresses: readonly string[], focused: string | null): LiveCwd {
  const [dirs, setDirs] = useState<readonly CwdDir[]>([]);
  const asked = useRef(new Map<string, number>());
  const inFlight = useRef(new Set<string>());
  const lastFocus = useRef<string | null>(null);
  // 刚由 `POST /api/terminals` 的回复告知目录的地址：焦点落到它身上时不必再问一次（那个目录就是刚刚的起点）。
  const fresh = useRef(new Set<string>());

  const ask = useCallback((address: string): void => {
    if (inFlight.current.has(address)) return;
    inFlight.current.add(address);
    asked.current.set(address, Date.now());
    api.terminal.cwd(address).then(
      (reply) => setDirs((prev) => withCwd(prev, readCwd(reply.data))),
      // 404 / 409 / 502 / 断网：目录只是锦上添花，静默退回启动目录（忘掉读到过的，别显示一个过时的目录）。
      () => setDirs((prev) => withoutCwd(prev, address)),
    ).finally(() => inFlight.current.delete(address));
  }, []);

  // 焦点换了、或工作区里开着的终端变了：问到点的那些（焦点那一格无论如何都问）。
  useEffect(() => {
    const focusChanged = lastFocus.current !== focused;
    lastFocus.current = focused;
    for (const address of cwdWanted(focused, addresses, asked.current, Date.now(), LIVE_CWD_MS, focusChanged)) {
      // 刚开出来的 shell：起点目录已经在 `remember` 里，别为了让焦点变化立刻多问一次。
      if (fresh.current.delete(address)) continue;
      ask(address);
    }
  }, [addresses, focused, ask]);

  // 慢轮询：其余终端每 `LIVE_CWD_MS` 重读一次，`cd` 之后标题栏不会一直停在旧目录上。
  useInterval(() => {
    for (const address of cwdWanted(focused, addresses, asked.current, Date.now(), LIVE_CWD_MS, false)) {
      ask(address);
    }
  }, LIVE_CWD_MS);

  const read = useCallback(async (address: string): Promise<string | null> => {
    try {
      const reply = await api.terminal.cwd(address);
      setDirs((prev) => withCwd(prev, readCwd(reply.data)));
      return reply.data.cwd;
    } catch {
      return null;
    }
  }, []);

  const remember = useCallback((address: string, cwd: string): void => {
    asked.current.set(address, Date.now());
    fresh.current.add(address);
    setDirs((prev) => withCwd(prev, { address, cwd }));
  }, []);

  return { dirs, read, remember };
}
