// 全局未保存登记（PLAN §4.9 的「切员工 / 删除员工 / 切页面先提示」）。
//
// 用模块级 Map 而不是 React context：切换员工、删除员工都发生在 App.tsx 与弹层的事件
// 处理器里，而 Provider 要求把状态抬到根组件、再一路传下去；编辑器在卸载时也必须能注销自己，
// 所以按 key 登记、随组件卸载删除最省事。
//
// 提示用应用内的确认框（`DiscardConfirmHost`，挂在 App 里），不用浏览器原生确认框：
// 原生框看上去像浏览器不像 app（用户 2026-11-30）。同理不再拦关页事件——它只能弹浏览器
// 自己的框；关窗口时未保存的修改不再提示。
//
// 这个文件不引 React（登记用的 hook 在 `useDirty.ts`），好让 `make web-test` 直接跑它的单测。

/** key → 给用户看的名字（调用点用 `t()` 取好再登记，例如「PROFILE.md」）。 */
const entries = new Map<string, string>();

/** 真正弹框的函数，由 `DiscardConfirmHost` 挂载时登记；返回 `true` = 放弃修改。 */
export type DiscardAsker = (labels: string[]) => Promise<boolean>;

let asker: DiscardAsker | null = null;
/** 正在等用户回答的那一问：确认框是模态的，同一时刻只问一次。 */
let asking: Promise<boolean> | null = null;

/** 登记 / 注销弹框函数（`null`）。只给 `DiscardConfirmHost` 和单测用。 */
export function setDiscardAsker(next: DiscardAsker | null): void {
  asker = next;
}

/** 登记一个有未保存修改的编辑器；同一个 key 重复登记以最后一次为准。组件里用 `useDirty`。 */
export function markDirty(key: string, label: string): void {
  entries.set(key, label);
}

export function clearDirty(key: string): void {
  entries.delete(key);
}

/** 当前有未保存修改的那些名字。 */
export function dirtyLabels(): string[] {
  return [...entries.values()];
}

/** 有未保存修改吗。 */
export function hasDirty(): boolean {
  return entries.size > 0;
}

/**
 * 放弃修改前问一句；没有脏文档返回 `true`（调用方不用自己判断）。
 * 返回 `false` 表示用户选择继续编辑，调用方必须中止这次切换。
 *
 * 已经有一问在等回答时，后来的这次直接当作「继续编辑」：前一问的答案只属于前一次切换。
 * 没有挂确认框（`DiscardConfirmHost` 没渲染）时同样不放行——宁可切不走，也不静默丢修改。
 */
export function confirmDiscard(): Promise<boolean> {
  const labels = dirtyLabels();
  if (labels.length === 0) return Promise.resolve(true);
  if (asker === null || asking !== null) return Promise.resolve(false);
  const question = asker(labels).finally(() => {
    asking = null;
  });
  asking = question;
  return question;
}
