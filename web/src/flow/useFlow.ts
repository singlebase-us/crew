// 协作图的数据 hook（PLAN §4.16、§4.17）：轮询 `/api/flow/graph`（3 秒）和
// `/api/flow/activity`（5 秒），合成 `FlowGraph`。
//
// 只在协作图页挂载、并且 `document.visibilityState = "visible"` 时请求；上一次还没回来就
// 跳过这一轮（同 App.tsx 的 instancesInFlight）。失败时保留上一次的数据，只报错误。

import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { api } from "../api/endpoints";
import { HttpError, explain } from "../api/client";
import type { FlowActivityReply, FlowGraphReply } from "../api/types";
import { buildFlow, type ActivityState, type FlowGraph } from "./model.ts";

export const GRAPH_MS = 3000;
export const ACTIVITY_MS = 5000;

export interface FlowData {
  /** 第一次成功之前为 `null`。 */
  flow: FlowGraph | null;
  /** `/api/flow/graph` 最近一次失败的原因；成功后清空。 */
  error: string | null;
  /** `/api/flow/activity` 最近一次失败的原因（404 不算错，记为 `disabled`）。 */
  activityError: string | null;
  loading: boolean;
}

function describe(err: unknown): string {
  const { message, hint } = explain(err);
  return hint ? `${message}（提示：${hint}）` : message;
}

const visible = (): boolean => document.visibilityState === "visible";

/** 定时调用 `fn`，页面不可见时停；重新可见时立刻补一次。 */
function useVisiblePoll(fn: () => void, ms: number): void {
  const fnRef = useRef(fn);
  fnRef.current = fn;
  useEffect(() => {
    const tick = () => {
      if (visible()) fnRef.current();
    };
    tick();
    const id = window.setInterval(tick, ms);
    document.addEventListener("visibilitychange", tick);
    return () => {
      window.clearInterval(id);
      document.removeEventListener("visibilitychange", tick);
    };
  }, [ms]);
}

export function useFlow(): FlowData {
  const [graph, setGraph] = useState<FlowGraphReply | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [activity, setActivity] = useState<FlowActivityReply | null>(null);
  const [activityState, setActivityState] = useState<ActivityState>("loading");
  const [activityError, setActivityError] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);

  const graphInFlight = useRef(false);
  const refreshGraph = useCallback(() => {
    if (graphInFlight.current) return;
    graphInFlight.current = true;
    api
      .flowGraph()
      .then(
        (reply) => {
          setGraph(reply.data);
          setError(null);
        },
        (err: unknown) => setError(describe(err)),
      )
      .finally(() => {
        graphInFlight.current = false;
        setLoading(false);
      });
  }, []);

  // 404 = FL2 还没合并：这次进页面不再请求，免得每 5 秒在 console 里留一条 404。
  const activityOff = useRef(false);
  const activityInFlight = useRef(false);
  const refreshActivity = useCallback(() => {
    if (activityOff.current || activityInFlight.current) return;
    activityInFlight.current = true;
    api
      .flowActivity()
      .then(
        (reply) => {
          setActivity(reply.data);
          setActivityState("ok");
          setActivityError(null);
        },
        (err: unknown) => {
          if (err instanceof HttpError && err.status === 404) {
            activityOff.current = true;
            setActivity(null);
            setActivityState("disabled");
            setActivityError(null);
            return;
          }
          setActivityState("error");
          setActivityError(describe(err));
        },
      )
      .finally(() => {
        activityInFlight.current = false;
      });
  }, []);

  useVisiblePoll(refreshGraph, GRAPH_MS);
  useVisiblePoll(refreshActivity, ACTIVITY_MS);

  const flow = useMemo(
    () => (graph === null ? null : buildFlow(graph, activity, activityState)),
    [graph, activity, activityState],
  );
  return { flow, error, activityError, loading };
}
