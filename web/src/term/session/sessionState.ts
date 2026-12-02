// 一个终端会话的连接状态（PLAN §4.23 第 11 条、§4.26）：纯数据 + 纯函数，`TermSessions` 照着它走。
//
// 断开后先读一次 `/api/terminals/<addr>/screen` 判断原因：读得到画面 → 终端还在，马上重连（握手都
// 没成功就是终端已退出：会话结束，格子由工作区移除，不留快照、不盖提示，§4.26 交互模型 v2 X1）；
// 连不上 serve → 退避重试；别的错误照原样显示 hint。连上不久又断，算一次「刚连上就断」；连续几次就
// 不再自动重连，免得来回闪。
//
// 服务端知道终端已经结束时（hc 关了通道且 `hc get` 是 finished）直接用关闭码 4000 收尾，reason 带退出码
// （PLAN §4.26 V2-be）：收到就结束，不再绕「重连 → 握手失败」。
//
// 「正在重新连接」要断开满 1 秒才显示（X5）：重连通常几百毫秒就好，一闪而过的提示只是噪音。

import type { Deferred } from "../../api/client";
import type { Size } from "../size";

/** 盖在终端上的提示；连接正常时为 `null`，什么都不显示。 */
export type Notice =
  /** 实时画面断了、终端还在。`retrying` 为假：刚连上就断了好几次，不再自动重连。 */
  | { kind: "lost"; retrying: boolean }
  /** 连不上 crew serve（关掉了，或者网络断了），在退避重试。 */
  | { kind: "offline" }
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

export type DropDecision =
  /** 终端已经结束：会话不再重连，交给工作区移除格子（X1）。 */
  | { ended: true }
  | Continue;

/** 终端还在（或判断不了）：显示什么、要不要重连。 */
export interface Continue {
  ended: false;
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
      ended: false,
      notice: { kind: "offline" },
      snapshot: false,
      reconnectMs: Math.min(OFFLINE_RETRY_MS * 2 ** retry.offline, OFFLINE_RETRY_MAX_MS),
      retry: { ...retry, offline: retry.offline + 1 },
    };
  }
  if (probe.kind === "error") {
    return { ended: false, notice: { kind: "failed", failure: { err: probe.err } }, snapshot: false, reconnectMs: null, retry };
  }
  // 读得到画面：serve 还在。
  const reached = { ...retry, offline: 0 };
  // 握手没成、画面却读得到：hc 不让 attach，终端已经结束了。
  if (lived === null) return { ended: true };
  const quickDrops = lived < STABLE_MS ? retry.quickDrops + 1 : 0;
  if (quickDrops >= MAX_QUICK_DROPS) {
    return {
      ended: false,
      notice: { kind: "lost", retrying: false },
      snapshot: true,
      reconnectMs: null,
      retry: { ...reached, quickDrops },
    };
  }
  // 马上重连：留着刚才的实时画面（快照不带颜色，换上去反而闪一下）。
  return {
    ended: false,
    notice: { kind: "lost", retrying: true },
    snapshot: false,
    reconnectMs: RECONNECT_MS,
    retry: { ...reached, quickDrops },
  };
}

// 断开多久之后才显示「正在重新连接」（X5）。
export const LOST_NOTICE_MS = 1000;

/**
 * 提示要等多久才显示：自动重连中的「实时画面断开了」从断开那一刻算满 `LOST_NOTICE_MS`，其余提示（连不上
 * serve、不再重连、别的错误）马上显示。`sinceDrop` 是从这一轮第一次断开到现在的毫秒数。
 */
export function noticeDelayMs(notice: Notice, sinceDrop: number): number {
  if (notice.kind !== "lost" || !notice.retrying) return 0;
  return Math.max(0, LOST_NOTICE_MS - sinceDrop);
}

/** 服务端说「终端已经结束」用的关闭码（PLAN §4.26 V2-be）；其余断开仍是 1000。 */
export const EXITED_CLOSE_CODE = 4000;

/**
 * WebSocket 的关闭码与 reason → 终端是不是已经结束、退出码是多少。不是 4000 时为 `null`（照常诊断）；
 * 是 4000 但 reason 读不出退出码时 `exitCode` 为 `null`（结束了，只是不知道退出码，不弹提示）。
 */
export function exitOf(code: number, reason: string): { exitCode: number | null } | null {
  if (code !== EXITED_CLOSE_CODE) return null;
  try {
    const parsed: unknown = JSON.parse(reason);
    if (typeof parsed === "object" && parsed !== null && "exit_code" in parsed) {
      const value = parsed.exit_code;
      if (typeof value === "number" && Number.isInteger(value)) return { exitCode: value };
    }
  } catch {
    // reason 不是 JSON：仍然算结束。
  }
  return { exitCode: null };
}
