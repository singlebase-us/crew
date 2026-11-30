// 一个终端会话的连接状态（PLAN §4.23 第 11 条、§4.26）：纯数据 + 纯函数，`TermSessions` 照着它走。
//
// 断开后先读一次 `/api/terminals/<addr>/screen` 判断原因：读得到画面 → 终端还在，马上重连（握手都
// 没成功就是终端已退出，画面换成它最后的快照）；连不上 serve → 退避重试；别的错误照原样显示 hint。
// 连上不久又断，算一次「刚连上就断」；连续几次就不再自动重连，免得来回闪。

import type { Deferred } from "../../api/client";
import type { Size } from "../size";

/** 盖在终端上的提示；连接正常时为 `null`，什么都不显示。 */
export type Notice =
  /** 实时画面断了、终端还在。`retrying` 为假：刚连上就断了好几次，不再自动重连。 */
  | { kind: "lost"; retrying: boolean }
  /** 连不上 crew serve（关掉了，或者网络断了），在退避重试。 */
  | { kind: "offline" }
  /** 终端已经结束：画面是它最后的快照。 */
  | { kind: "exited" }
  /** 别的错误（终端不存在、cookie 失效…）：照原样显示 hint，不自动重试。 */
  | { kind: "failed"; failure: Deferred };

/** 面板要画的全部状态（`TermHandle.subscribe` 推出来的）。 */
export interface SessionState {
  /** 只作为 `.term-stage[data-state]` 给验证用，不显示。 */
  phase: "connecting" | "live" | "idle";
  notice: Notice | null;
  /** `.term-host[data-renderer]`：WebGL 渲染时 DOM 里没有逐行的元素可数。 */
  renderer: "webgl" | "dom" | null;
  /** `.term-host[data-cols]` / `[data-rows]`。 */
  grid: Size | null;
}

export const INITIAL_STATE: SessionState = { phase: "connecting", notice: null, renderer: null, grid: null };

// 实时画面断了、终端还在：隔这么久重连（给服务端一点时间放掉旧连接）。
export const RECONNECT_MS = 300;
// 连上不到这么久又断，算一次「刚连上就断」；连续 `MAX_QUICK_DROPS` 次就不再自动重连。
export const STABLE_MS = 3000;
export const MAX_QUICK_DROPS = 3;
// 连不上 serve 时的重试间隔：1 s 起翻倍，最多 10 s。
export const OFFLINE_RETRY_MS = 1000;
export const OFFLINE_RETRY_MAX_MS = 10_000;

/** 跨连接记着的重试计数；换终端、手动重连时清零。 */
export interface RetryCount {
  /** 连续「刚连上就断」的次数。 */
  quickDrops: number;
  /** 连续连不上 serve 的次数。 */
  offline: number;
}

export const NO_RETRIES: RetryCount = { quickDrops: 0, offline: 0 };

/** 断开后读 `/screen` 的结果。 */
export type Probe =
  | { kind: "screen" }
  /** 连不上 serve（`NetworkError`）。 */
  | { kind: "network" }
  | { kind: "error"; err: unknown };

export interface DropDecision {
  notice: Notice;
  /** 把画面换成 `/screen` 读到的快照。 */
  snapshot: boolean;
  /** 隔多久重连同一个终端；`null` 不自动重连。 */
  reconnectMs: number | null;
  retry: RetryCount;
}

/**
 * 连接断了（或握手没成）之后怎么办。`lived` 是握手成功到断开的毫秒数，握手没成功为 `null`。
 */
export function afterDrop(lived: number | null, probe: Probe, retry: RetryCount): DropDecision {
  if (probe.kind === "network") {
    return {
      notice: { kind: "offline" },
      snapshot: false,
      reconnectMs: Math.min(OFFLINE_RETRY_MS * 2 ** retry.offline, OFFLINE_RETRY_MAX_MS),
      retry: { ...retry, offline: retry.offline + 1 },
    };
  }
  if (probe.kind === "error") {
    return { notice: { kind: "failed", failure: { err: probe.err } }, snapshot: false, reconnectMs: null, retry };
  }
  // 读得到画面：serve 还在。
  const reached = { ...retry, offline: 0 };
  // 握手没成、画面却读得到：hc 不让 attach，终端已经结束了。
  if (lived === null) return { notice: { kind: "exited" }, snapshot: true, reconnectMs: null, retry: reached };
  const quickDrops = lived < STABLE_MS ? retry.quickDrops + 1 : 0;
  if (quickDrops >= MAX_QUICK_DROPS) {
    return { notice: { kind: "lost", retrying: false }, snapshot: true, reconnectMs: null, retry: { ...reached, quickDrops } };
  }
  // 马上重连：留着刚才的实时画面（快照不带颜色，换上去反而闪一下）。
  return { notice: { kind: "lost", retrying: true }, snapshot: false, reconnectMs: RECONNECT_MS, retry: { ...reached, quickDrops } };
}
