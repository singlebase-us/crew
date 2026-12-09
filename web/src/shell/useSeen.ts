// 在看就写已读（PLAN §4.26「在看与已读」）：判断在 `seen.ts` 的纯函数，这里只接 DOM、请求和状态。

import { useEffect, useRef, useSyncExternalStore } from "react";
import { HttpError } from "../api/client";
import { api } from "../api/endpoints";
import type { Instances } from "../api/types";
import { useFullscreenOn } from "../flow/fullscreen";
import type { Workspace } from "../workspace/model/sheets.ts";
import { lookingAt, type SeenTerminal, seenWrites, settleWritten } from "../seen.ts";
import { seenWritten, setSeenWritten } from "../seenStore.ts";

/** 实例与组头：能被看、带 `turn` / `seen_turn` 的终端。 */
function seenTerminals(instances: Instances | null): SeenTerminal[] {
  if (instances === null) return [];
  const parents = (instances.tree ?? []).flatMap((group) => (group.parent === null ? [] : [group.parent]));
  return [...instances.terminals, ...parents];
}

/** 挂在 `App`：轮询结果、当前标签页、窗口前后台、协作图铺满任一变了就重算一次。 */
export function useSeen(instances: Instances | null, workspace: Workspace): void {
  const looked = useRef<ReadonlyMap<string, number>>(new Map());
  const windowChanges = useSyncExternalStore(windowSubscribe, () => windowTick);
  // 铺满的协作图盖住了同一页的终端（`flow/fullscreen.ts`）。
  const flowCovers = useFullscreenOn();

  useEffect(() => {
    const terminals = seenTerminals(instances);
    setSeenWritten(settleWritten(seenWritten(), terminals));
    const looking = flowCovers
      ? new Set<string>()
      : lookingAt({ visible: document.visibilityState === "visible", focused: document.hasFocus(), workspace });
    const plan = seenWrites(looking, terminals, looked.current, seenWritten());
    looked.current = plan.looked;
    if (plan.writes.length === 0) return;
    const next = new Map(seenWritten());
    for (const { address, turn } of plan.writes) next.set(address, turn);
    setSeenWritten(next);
    for (const { address, turn } of plan.writes) {
      api.terminal.markSeen(address, turn).catch((err: unknown) => {
        // 写失败：撤掉本页的值，显示回到接口的已读轮次。
        if (seenWritten().get(address) === turn) {
          const rest = new Map(seenWritten());
          rest.delete(address);
          setSeenWritten(rest);
        }
        // 4xx 是不会自己好的拒绝（不归网页管、轮次对不上）：这一轮不再试，免得每次轮询都发一遍。
        // 网络错误与 5xx（hc 暂时不在）才删 `looked`，下次轮询重试。
        if (err instanceof HttpError && err.status < 500) return;
        if (looked.current.get(address) === turn) {
          const rest = new Map(looked.current);
          rest.delete(address);
          looked.current = rest;
        }
      });
    }
  }, [instances, workspace, flowCovers, windowChanges]);
}

// 窗口的前后台：focus / blur / visibilitychange 各让快照变一次，`useSeen` 的 effect 随之重算。
let windowTick = 0;
function windowSubscribe(listener: () => void): () => void {
  const onChange = () => {
    windowTick += 1;
    listener();
  };
  window.addEventListener("focus", onChange);
  window.addEventListener("blur", onChange);
  document.addEventListener("visibilitychange", onChange);
  return () => {
    window.removeEventListener("focus", onChange);
    window.removeEventListener("blur", onChange);
    document.removeEventListener("visibilitychange", onChange);
  };
}
