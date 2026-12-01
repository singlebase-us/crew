// 「正在结束」的终端集合（用户 2026-11-30）：点「结束」的同一帧先藏起来，kill 在后台跑。
//
// 集合放在这里（`App`）是因为左栏和协作图共用它：结束一个组头会连带结束下级，两个界面要同时
// 消失。放出来的时机由数据决定，不由 kill 的响应决定：两侧的界面数据都不再列出这些地址（并集，
// §4.8），才把它们从集合里放出来；否则结束前发出的轮询响应会让行 / 节点闪回来。协作图页没
// 挂载时 `flowShown(null)`，只看左栏的数据；挂载着却不列某个地址时不算它结束。

import { useCallback, useMemo, useRef, useState } from "react";
import type { Instances } from "../api/types";
import type { FlowGraph } from "../flow/model.ts";
import {
  NO_ENDS,
  beginEnd,
  confirmEnds,
  failedEnd,
  flowPresent,
  presentAddresses,
  stillShown,
  type PendingEnds,
} from "./pendingEnd.ts";

/** 结束一个终端时要用的两个动作：先藏（同一帧），失败再放出来。 */
export interface Ending {
  pending: PendingEnds;
  begin: (addresses: readonly string[]) => void;
  fail: (addresses: readonly string[]) => void;
}

export interface OptimisticEnds {
  ending: Ending;
  /** 左栏数据到手（每次成功刷新都调）。 */
  instancesShown: (instances: Instances) => void;
  /** 协作图数据到手；`null` = 协作图页没挂载，不再参与确认。 */
  flowShown: (flow: FlowGraph | null) => void;
}

export function useOptimisticEnds(): OptimisticEnds {
  const [pending, setPending] = useState<PendingEnds>(NO_ENDS);
  // 两侧数据里最近一次还在的地址；`null` = 这一侧还没有数据。
  const shown = useRef<{ instances: ReadonlySet<string> | null; flow: ReadonlySet<string> | null }>({
    instances: null,
    flow: null,
  });

  const prune = useCallback(() => {
    const { instances, flow } = shown.current;
    // 左栏还没有数据时确认不了任何东西：先留着，免得刚点就放出来。
    if (instances === null) return;
    setPending((prev) => confirmEnds(prev, stillShown(instances, flow)));
  }, []);

  const begin = useCallback((addresses: readonly string[]) => {
    setPending((prev) => beginEnd(prev, addresses));
  }, []);
  const fail = useCallback((addresses: readonly string[]) => {
    setPending((prev) => failedEnd(prev, addresses));
  }, []);
  const instancesShown = useCallback(
    (instances: Instances) => {
      shown.current.instances = presentAddresses(instances);
      prune();
    },
    [prune],
  );
  const flowShown = useCallback(
    (flow: FlowGraph | null) => {
      shown.current.flow = flow === null ? null : flowPresent(flow);
      prune();
    },
    [prune],
  );

  const ending = useMemo<Ending>(() => ({ pending, begin, fail }), [pending, begin, fail]);
  return { ending, instancesShown, flowShown };
}
