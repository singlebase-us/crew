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

/** key → 给用户看的名字（调用点用 `t()` 取好再登记，例如「PROFILE.md」）与所属员工。 */
const entries = new Map<string, { label: string; owner: string }>();

/**
 * 真正弹框的函数，由 `DiscardConfirmHost` 挂载时登记；返回 `true` = 放弃修改。`owner` 是问的是哪个员工的修改
 * （对话框里写明是谁的），不按员工问时为 `null`。
 */
export type DiscardAsker = (labels: string[], owner: string | null) => Promise<boolean>;

let asker: DiscardAsker | null = null;
/** 正在等用户回答的那一问：确认框是模态的，同一时刻只问一次。 */
let asking: Promise<boolean> | null = null;

/** 登记 / 注销弹框函数（`null`）。只给 `DiscardConfirmHost` 和单测用。 */
export function setDiscardAsker(next: DiscardAsker | null): void {
  asker = next;
}

/**
 * 登记一个有未保存修改的编辑器；同一个 key 重复登记以最后一次为准。组件里用 `useDirty`。
 *
 * `owner` 是这份修改属于哪个员工：标签页上的圆点靠它认人，不靠 key 的拼写（key 里带员工名只是
 * 顺带，`memory:<员工>:<条目>` 的最后一段就不是员工名）。没有所属员工的编辑器传空串。
 */
export function markDirty(key: string, label: string, owner: string): void {
  const previous = entries.get(key);
  if (previous !== undefined && previous.label === label && previous.owner === owner) return;
  entries.set(key, { label, owner });
  announce();
}

export function clearDirty(key: string): void {
  if (!entries.delete(key)) return;
  announce();
}

/** 当前有未保存修改的那些名字。 */
export function dirtyLabels(): string[] {
  return [...entries.values()].map((entry) => entry.label);
}

/** 当前有未保存修改的员工（去重；没有所属员工的空串不出现）。 */
export function dirtyOwners(): string[] {
  const owners = new Set<string>();
  for (const entry of entries.values()) if (entry.owner !== "") owners.add(entry.owner);
  return [...owners];
}

/** 当前有未保存修改的那些 key（标签页靠它判断自己那一页有没有圆点）。 */
export function dirtyKeys(): string[] {
  return [...entries.keys()];
}

/** 登记 / 注销时通知订阅者：标签栏在顶栏里，编辑发生在页面里，靠这条线把「有未保存修改」传上去。 */
type Listener = () => void;
const listeners = new Set<Listener>();

export function subscribeDirty(listener: Listener): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

function announce(): void {
  for (const listener of listeners) listener();
}

/** 有未保存修改吗。 */
export function hasDirty(): boolean {
  return entries.size > 0;
}

/**
 * 放弃修改前问一句；没有脏文档返回 `true`（调用方不用自己判断）。
 * 返回 `false` 表示用户选择继续编辑，调用方必须中止这次切换。
 *
 * `owner` 给了就只看这个员工的修改（交互模型 v2 起每个员工一个员工页：关干净的 bob 页不能问 alice 的修改，
 * V1 评审 U1），对话框里写明是谁的；不给就看全部。
 *
 * 已经有一问在等回答时，后来的这次直接当作「继续编辑」：前一问的答案只属于前一次切换。
 * 没有挂确认框（`DiscardConfirmHost` 没渲染）时同样不放行——宁可切不走，也不静默丢修改。
 */
export function confirmDiscard(owner?: string): Promise<boolean> {
  const labels = [...entries.values()]
    .filter((entry) => owner === undefined || entry.owner === owner)
    .map((entry) => entry.label);
  if (labels.length === 0) return Promise.resolve(true);
  if (asker === null || asking !== null) return Promise.resolve(false);
  const question = asker(labels, owner ?? null).finally(() => {
    asking = null;
  });
  asking = question;
  return question;
}
