// WebGL 上下文的预算（PLAN §4.26「停放」）：浏览器对同时存在的 WebGL 上下文有上限（Chromium 16 个，满了就丢
// 最早的那个——可能正是看得见的终端）。停放的终端原来当场交还上下文，但切回来时新建的 WebGL 渲染要一帧之后
// 才画得出东西，第一帧是一块空白。所以最近停放的几个留着上下文，总数超过预算才交还，停放最久的先还；
// 看得见的永远不还。纯函数，单测在 `glBudget.test.ts`。

/** 同时拿着 WebGL 的终端最多这么多个（看得见的不受限）：离 Chromium 的 16 个留一半余量。 */
export const GL_BUDGET = 8;

export interface GlHolder<T> {
  item: T;
  visible: boolean;
  /** 最近一次停放的时刻；越小停放越久。 */
  parkedAt: number;
}

/** 要交还 WebGL 的那些：总数超出 `budget` 的部分，从停放最久的开始，只挑看不见的。 */
export function glToRelease<T>(holders: readonly GlHolder<T>[], budget: number): T[] {
  const over = holders.length - budget;
  if (over <= 0) return [];
  return holders
    .filter((holder) => !holder.visible)
    .sort((a, b) => a.parkedAt - b.parkedAt)
    .slice(0, over)
    .map((holder) => holder.item);
}
