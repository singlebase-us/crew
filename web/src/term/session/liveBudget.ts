// 停放终端的淘汰（PLAN §4.26「停放的终端按活跃度淘汰」，用户 2026-12-07）：停放已经关了 WS，但 xterm 的滚动
// 缓冲（满 5000 行约 18 MB）和 WebGL 上下文（7–17 MB）还留着。打开的终端多了，看不见的那些按最近活跃时刻
// 淘汰（销毁 xterm 与 WebGL，切回来时带 history 重连补回）。WebGL 只在活终端上，所以这里也就是 WebGL 的预算
// （取代 `glBudget.ts`）。纯函数，单测在 `liveBudget.test.ts`。

/** 同时拿着 xterm 的终端最多这么多个（看得见的不受限）：也是 WebGL 上下文数，离 Chromium 的 16 个留一半余量。 */
export const LIVE_BUDGET = 8;
/** 打开的终端不超过这么多个时不淘汰；TTL 淘汰也只淘汰到剩这么多个活终端为止。 */
export const KEEP_ALL_UNTIL = 3;
/** 看不见、这么久没用过的终端淘汰（用户没指定，Commander 2026-12-07 暂定 10 分钟）。 */
export const IDLE_TTL_MS = 10 * 60_000;

export interface Limits {
  budget: number;
  keep: number;
  ttlMs: number;
}

export const LIMITS: Limits = { budget: LIVE_BUDGET, keep: KEEP_ALL_UNTIL, ttlMs: IDLE_TTL_MS };

export interface LiveEntry<T> {
  item: T;
  visible: boolean;
  /** 拿着 xterm（没被淘汰）。 */
  live: boolean;
  /** 最近一次用户用它的时刻（`touched`）。 */
  lastActive: number;
}

export interface EvictPlan<T> {
  evict: T[];
  /** 下一次要再判的时刻（最早的那个看不见的活终端满 TTL 时）；没有要等的为 `null`。 */
  recheckAt: number | null;
}

/** 打开着的全部终端（`entries`，含看得见的和已淘汰的）→ 现在要淘汰哪些、什么时候再判。 */
export function toEvict<T>(entries: readonly LiveEntry<T>[], now: number, limits: Limits = LIMITS): EvictPlan<T> {
  if (entries.length <= limits.keep) return { evict: [], recheckAt: null };
  let live = entries.filter((entry) => entry.live).length;
  const hidden = entries
    .filter((entry) => entry.live && !entry.visible)
    .sort((a, b) => a.lastActive - b.lastActive);
  const evict: T[] = [];
  let recheckAt: number | null = null;
  for (const entry of hidden) {
    // LRU：超出预算的部分，从最久没用的看不见的开始。TTL：其余满 TTL 的，淘汰到只剩 `keep` 个活终端为止；
    // 按最近活跃排好了序，遇到第一个没满的就停，它满 TTL 的时刻就是下一次要判的时刻。
    const overBudget = live > limits.budget;
    if (!overBudget && live <= limits.keep) break;
    if (!overBudget && now - entry.lastActive < limits.ttlMs) {
      recheckAt = entry.lastActive + limits.ttlMs;
      break;
    }
    evict.push(entry.item);
    live -= 1;
  }
  return { evict, recheckAt };
}

/** 会话上发生的事。只有用户动作和可见性变化算「用过」；终端输出不算。 */
export type Touch = "input" | "focus" | "shown" | "hidden" | "output";

/** 事件之后的最近活跃时刻。 */
export function touched(lastActive: number, touch: Touch, now: number): number {
  return touch === "output" ? lastActive : Math.max(lastActive, now);
}
