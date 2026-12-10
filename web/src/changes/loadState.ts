// 改动视图读取状态的纯函数（PLAN §4.40.5）：历史的请求键、轮询失败后留什么。不 import React、不碰 DOM，
// `source.test.ts` 直接测；`useChanges.ts` 只把它们接进 hook。

import type { ChangesDetail } from "../api/types.ts";
import type { Load } from "./model.ts";

/**
 * 历史（`log`）的请求键：地址 + 详情的 `head` + `limit`。HEAD 变了或 `limit` 变大才换键重取，不定时轮询。
 * `head` 为 `null`（unborn，或还没成功读过详情）时不取。
 */
export function historyKey(address: string | null, head: string | null, limit: number): string | null {
  return address === null || head === null ? null : `${address}\n${head}\n${limit}`;
}

/**
 * 历史键里用的 `head`：详情这次成功就记下并用它；失败、载入中、没取（实例记了 `budget`）时沿用这个地址上一次
 * 成功的，免得历史跟着详情的起落来回重取。`remembered` 由调用方按组件实例持有。
 */
export function successfulHead(remembered: Map<string, string | null>, address: string, detail: Load<ChangesDetail> | null): string | null {
  if (detail !== null && detail.kind === "ready" && detail.data.address === address) remembered.set(address, detail.data.head);
  return remembered.get(address) ?? null;
}

/**
 * 一次请求失败后的状态。轮询回 503（serve 的名额满了）：留着原样，不记错误行，下一轮再问；其余失败：同一个键上
 * 已有数据就留着并记 `stale`，没有就是错误。返回 `null` 表示不改。
 */
export function failedLoad<T>(prev: Load<T> | null, error: unknown, poll: boolean): Load<T> | null {
  const status = typeof error === "object" && error !== null ? (error as { status?: unknown }).status : undefined;
  if (poll && status === 503) return null;
  return prev !== null && prev.kind === "ready" ? { ...prev, stale: error } : { kind: "error", error };
}
