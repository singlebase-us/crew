// 一个终端会话的连接状态（PLAN §4.23 第 11 条、§4.26）：纯数据 + 纯函数，`TermSessions` 照着它走。
//
// 断开后先读一次 `/api/terminals/<addr>/screen` 判断原因：读得到画面 → serve 还在，静默重连；连不上 serve →
// 退避重试；别的错误照原样显示 hint。
//
// 「终端结束了」只认确认过的依据（§4.26 交互模型 v2 X1、X4，V2 评审 P2 2026-12-02）：服务端用关闭码 4000
// 收尾（hc 关了通道且 `hc get` 是 finished，reason 带退出码，V2-be）；`/api/instances` 不再列出它
// （`shell/gone.ts`）；断开后读 `/screen` 得到 404（hc 说这个地址不存在，`not_found`）——第三条给不在左栏里的
// 终端（`#term/<地址>` 打开的）一个确定的终点（V2 评审第二轮 P2）。这里不猜，断线一律静默重连、从不放弃：握手被拒（画面却读得到，可能只是 hc 这一次没让
// attach）、连上不久又断，都只让下一次重连等得更久（300 ms 起翻倍，最多 10 s），免得来回连得太勤；真结束了的
// 终端，下一次轮询会把格子移走。（取代 2026-11-29 的「连上不到 3 s 又断、连续 3 次 → 不再自动重连，换上快照」。）
//
// 「正在重新连接」要断开满 1 秒才显示（X5）：重连通常几百毫秒就好，一闪而过的提示只是噪音。

import type { Deferred } from "../../api/client";
import type { Size } from "../size";

/** 盖在终端上的提示；连接正常时为 `null`，什么都不显示。 */
export type Notice =
  /** 实时画面断了、终端还在，正在自动重连（断开满 1 秒才显示）。 */
  | { kind: "lost" }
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

// 实时画面断了、终端还在：隔这么久重连（给服务端一点时间放掉旧连接）；接连不稳时从这里翻倍。
export const RECONNECT_MS = 300;
// 连上这么久才断，算一次正常的断线：重连间隔回到 `RECONNECT_MS`。不到这么久就断（或者握手被拒），算一次「不稳」。
export const STABLE_MS = 3000;
// 重连间隔的上限（不稳时、连不上 serve 时都是）。
export const RETRY_MAX_MS = 10_000;
// 连不上 serve 时的重试间隔：1 s 起翻倍，最多 `RETRY_MAX_MS`。
export const OFFLINE_RETRY_MS = 1000;

/** 跨连接记着的重试计数；换终端、手动重连时清零。 */
export interface RetryCount {
  /** 连续「不稳」的次数：握手被拒、连上不到 `STABLE_MS` 又断。连上满 `STABLE_MS` 再断才清零。 */
  unstable: number;
  /** 连续连不上 serve 的次数。 */
  offline: number;
}

export const NO_RETRIES: RetryCount = { unstable: 0, offline: 0 };

/** 断开后读 `/screen` 的结果。 */
export type Probe =
  | { kind: "screen" }
  /** `/screen` 回 404：hc 不认识这个地址了（已经结束并被删掉，或者从来就没有）。 */
  | { kind: "missing" }
  /** 连不上 serve（`NetworkError`）。 */
  | { kind: "network" }
  | { kind: "error"; err: unknown };

/** 断开之后怎么办：hc 确认这个地址不存在了就结束会话（`end`），否则显示什么、要不要重连。 */
export type DropDecision = { end: true } | Reconnect;

export interface Reconnect {
  end: false;
  notice: Notice;
  /** 隔多久重连同一个终端；`null` 不自动重连（只有「别的错误」）。 */
  reconnectMs: number | null;
  retry: RetryCount;
}

/**
 * 连接断了（或握手没成）之后怎么办。`lived` 是握手成功到断开的毫秒数，握手没成功为 `null`。
 */
export function afterDrop(lived: number | null, probe: Probe, retry: RetryCount): DropDecision {
  // 确认过的终点：会话结束，格子由工作区移除；拿不到退出码，不弹提示。
  if (probe.kind === "missing") return { end: true };
  if (probe.kind === "network") {
    return {
      end: false,
      notice: { kind: "offline" },
      reconnectMs: Math.min(OFFLINE_RETRY_MS * 2 ** retry.offline, RETRY_MAX_MS),
      retry: { ...retry, offline: retry.offline + 1 },
    };
  }
  if (probe.kind === "error") {
    return { end: false, notice: { kind: "failed", failure: { err: probe.err } }, reconnectMs: null, retry };
  }
  // 读得到画面：serve 还在，静默重连（留着刚才的实时画面）。连得稳的断线马上重连；握手被拒、连上不久又断，
  // 按连续不稳的次数退避。
  if (lived !== null && lived >= STABLE_MS) {
    return { end: false, notice: { kind: "lost" }, reconnectMs: RECONNECT_MS, retry: { unstable: 0, offline: 0 } };
  }
  return {
    end: false,
    notice: { kind: "lost" },
    reconnectMs: Math.min(RECONNECT_MS * 2 ** retry.unstable, RETRY_MAX_MS),
    retry: { unstable: retry.unstable + 1, offline: 0 },
  };
}

// 正在等下一次自动重连时，用户聚焦这个格子或在里面按键 = 想现在就用它：跳过剩下的退避，立刻连一次
// （Commander 2026-12-02：不加「立即重连」按钮）。两次尝试至少隔这么久，按住一个键也不会连得太勤。
export const NUDGE_MIN_GAP_MS = RECONNECT_MS;

/**
 * 用户聚焦或按键时要不要立刻重连。`waitingMs` 是离已经排好的下一次自动重连还有多久，没有排（连着、正在握手、
 * 别的错误不重试、停放）时为 `null`；`sinceAttemptMs` 是离上一次开始握手过了多久。
 */
export function nudgeNow(waitingMs: number | null, sinceAttemptMs: number): boolean {
  return waitingMs !== null && waitingMs > 0 && sinceAttemptMs >= NUDGE_MIN_GAP_MS;
}

// 断开多久之后才显示「正在重新连接」（X5）。
export const LOST_NOTICE_MS = 1000;

/**
 * 提示要等多久才显示：自动重连中的「实时画面断开了」从断开那一刻算满 `LOST_NOTICE_MS`，其余提示（连不上
 * serve、别的错误）马上显示。`sinceDrop` 是从这一轮第一次断开到现在的毫秒数。
 */
export function noticeDelayMs(notice: Notice, sinceDrop: number): number {
  if (notice.kind !== "lost") return 0;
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
