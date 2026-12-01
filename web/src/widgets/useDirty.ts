// 编辑器把自己的未保存状态登记进 `dirty.ts` 的全局表（切员工 / 删除员工 / 切页面前会问）。

import { useEffect, useState } from "react";
import { clearDirty, dirtyOwners, markDirty, subscribeDirty } from "./dirty";

/**
 * 把「这个编辑器有未保存的修改」登记到全局表里；`dirty` 变 false 或组件卸载时自动注销。
 * 同一个 key 重复登记以最后一次为准（例如同一个档案页重开）。
 *
 * `owner` 是这份修改属于哪个员工（标签页上的圆点靠它认人，见 `dirty.ts` 的 `markDirty`）。
 */
export function useDirty(key: string, label: string, dirty: boolean, owner: string): void {
  useEffect(() => {
    if (!dirty) return;
    markDirty(key, label, owner);
    return () => clearDirty(key);
  }, [key, label, dirty, owner]);
}

/**
 * 当前有未保存修改的员工，跟着登记 / 注销实时更新（顶栏的标签页用它画圆点）。
 * 页面里编辑时 `useDirty` 改的是模块级的表，所以这里订阅一条通知，不能只在挂载时读一次。
 */
export function useDirtyOwners(): readonly string[] {
  const [owners, setOwners] = useState<readonly string[]>(dirtyOwners);
  useEffect(() => subscribeDirty(() => setOwners(dirtyOwners())), []);
  return owners;
}
