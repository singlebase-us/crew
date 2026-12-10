// 协作图的数据 hook（PLAN §4.16）：轮询 `/api/flow/graph`（3 秒），合成 `FlowGraph`。
//
// 只在协作图页挂载、并且 `document.visibilityState = "visible"` 时请求；上一次还没回来就
// 跳过这一轮（同 App.tsx 的 instancesInFlight）。失败时保留上一次的数据，只报错误。
// 离开页面（卸载）时 abort 在途请求，被 abort 的请求不改任何状态。

import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { api } from "../api/endpoints";
import { onHcCoreRestarted } from "../api/hc";
import type { Deferred } from "../api/client";
import type { FlowGraphReply } from "../api/types";
import { useSeenWritten } from "../seenStore";
import { buildFlow, type FlowGraph, type SnapshotIcon } from "./model.ts";

export const GRAPH_MS = 3000;

export interface FlowData {
  /** 第一次成功之前为 `null`。 */
  flow: FlowGraph | null;
  /** 最近一次失败的原始错误；成功后清空。渲染时再按当前语言展开。 */
  error: Deferred | null;
  loading: boolean;
  /** 立刻重读一次（结束一个实例之后用，不等下一轮轮询）。 */
  refresh: () => void;
}

const visible = (): boolean => document.visibilityState === "visible";

/** 定时调用 `fn`，页面不可见时停；重新可见时立刻补一次。卸载时 abort 传给 `fn` 的 signal。
 * 返回的函数可以立刻补一次（用户动作之后不必等下一轮）。 */
function useVisiblePoll(fn: (signal: AbortSignal) => void, ms: number): () => void {
  const fnRef = useRef(fn);
  fnRef.current = fn;
  const signalRef = useRef<AbortSignal | null>(null);
  useEffect(() => {
    const controller = new AbortController();
    signalRef.current = controller.signal;
    const tick = () => {
      if (visible()) fnRef.current(controller.signal);
    };
    tick();
    const id = window.setInterval(tick, ms);
    document.addEventListener("visibilitychange", tick);
    return () => {
      window.clearInterval(id);
      document.removeEventListener("visibilitychange", tick);
      signalRef.current = null;
      controller.abort();
    };
  }, [ms]);
  return useCallback(() => {
    const signal = signalRef.current;
    if (signal !== null && visible()) fnRef.current(signal);
  }, []);
}

/**
 * 在途请求按 signal 记：被 abort 的旧请求不挡新挂载的请求（StrictMode 开发模式下会
 * 挂载、卸载、再挂载一次，旧请求的 finally 还没跑）。
 */
function busy(inFlight: { current: AbortSignal | null }): boolean {
  return inFlight.current !== null && !inFlight.current.aborted;
}

export function useFlow(statuses: ReadonlyMap<string, SnapshotIcon> | null = null): FlowData {
  /**
   * 一次回复：`receivedMs` 是收到时本机的钟（工作时长按它把 serve 的钟换到本机，PLAN §4.38.5）。已读轮次
   * （`written`）在两次回复之间也会变，所以图在渲染时用它现算，这里只存原料。
   */
  const [graph, setGraph] = useState<{ reply: FlowGraphReply; receivedMs: number } | null>(null);
  const [error, setError] = useState<Deferred | null>(null);
  const [loading, setLoading] = useState(true);

  const graphInFlight = useRef<AbortSignal | null>(null);
  const refreshGraph = useCallback((signal: AbortSignal) => {
    if (busy(graphInFlight)) return;
    graphInFlight.current = signal;
    api
      .flowGraph(signal)
      .then(
        (reply) => {
          if (signal.aborted) return;
          // 收到回复时本机的钟：节点上的工作时长按它把 serve 的钟换到本机（PLAN §4.38）。
          const receivedMs = Date.now();
          setGraph({ reply: reply.data, receivedMs });
          setError(null);
        },
        (err: unknown) => {
          if (!signal.aborted) setError({ err });
        },
      )
      .finally(() => {
        if (graphInFlight.current === signal) graphInFlight.current = null;
        if (!signal.aborted) setLoading(false);
      });
  }, []);

  const refresh = useVisiblePoll(refreshGraph, GRAPH_MS);
  // 更新 hc 后 core 重启过：协作图现在就重取，不等下一轮（PLAN §4.37.4）。
  useEffect(() => onHcCoreRestarted(refresh), [refresh]);

  const written = useSeenWritten();
  // 状态取 `App` 的 `instanceStatus`（三处共用一份快照，用户 2026-12-10）：蓝和绿同一帧切换，
  // 不再各自按两个 3 秒轮询的相位各算一遍。
  const flow = useMemo(
    () => (graph === null ? null : buildFlow(graph.reply, written, graph.receivedMs, statuses)),
    [graph, written, statuses],
  );
  return { flow, error, loading, refresh };
}
