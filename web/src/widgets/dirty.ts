// 全局未保存登记（PLAN §4.9 的「切员工 / 归档 / 关页面先提示」）。
//
// 用模块级 Map 而不是 React context：切换员工、归档、关标签页都发生在 App.tsx 与弹层的事件
// 处理器里，而 Provider 要求把状态抬到根组件、再一路传下去；编辑器在卸载时也必须能注销自己，
// 所以按 key 登记、随组件卸载删除最省事。
//
// 提示沿用旧网页的 `window.confirm`：它在任意事件处理器里都能同步问一句，
// 不需要为了一个确认框把弹层状态抬到根组件（旧实现 web/app.js 的 confirmDiscard 也是这么做的）。

import { useEffect } from "react";
import { SOURCE_LANG, isLang, type Msg, type Params } from "../i18n/core";
import { translate } from "../i18n/messages";

/** key → 给用户看的名字（调用点用 `t()` 取好再登记，例如「PROFILE.md」「交接」）。 */
const entries = new Map<string, string>();
let unloadBound = false;

/**
 * 这个模块不是 React 组件（调用方在 App.tsx 与弹层的事件处理器里），拿不到 `useT()`；
 * 语言由 `applyLang` 写在 `<html lang>` 上，这里按它取，取不到就用源语言。
 */
function text(key: Msg, params?: Params): string {
  const tag = document.documentElement.lang;
  return translate(isLang(tag) ? tag : SOURCE_LANG, key, params);
}

function bindUnload(): void {
  if (unloadBound) return;
  unloadBound = true;
  window.addEventListener("beforeunload", (event) => {
    if (entries.size === 0) return;
    event.preventDefault();
    // Chrome 仍然看 returnValue；类型里它是 string，赋空串即可（不会显示给用户）。
    (event as BeforeUnloadEvent & { returnValue: string }).returnValue = "";
  });
}

/**
 * 把「这个编辑器有未保存的修改」登记到全局表里；`dirty` 变 false 或组件卸载时自动注销。
 * 同一个 key 重复登记以最后一次为准（例如同一个档案页重开）。
 */
export function useDirty(key: string, label: string, dirty: boolean): void {
  useEffect(() => {
    if (!dirty) return;
    entries.set(key, label);
    bindUnload();
    return () => {
      entries.delete(key);
    };
  }, [key, label, dirty]);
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
 */
export async function confirmDiscard(): Promise<boolean> {
  const labels = dirtyLabels();
  if (labels.length === 0) return true;
  return window.confirm(
    text("Unsaved changes in {labels}. Discard them?", { labels: labels.join(text(", ")) }),
  );
}
