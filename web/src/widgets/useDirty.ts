// 编辑器把自己的未保存状态登记进 `dirty.ts` 的全局表（切员工 / 删除员工 / 切页面前会问）。

import { useEffect } from "react";
import { clearDirty, markDirty } from "./dirty";

/**
 * 把「这个编辑器有未保存的修改」登记到全局表里；`dirty` 变 false 或组件卸载时自动注销。
 * 同一个 key 重复登记以最后一次为准（例如同一个档案页重开）。
 */
export function useDirty(key: string, label: string, dirty: boolean): void {
  useEffect(() => {
    if (!dirty) return;
    markDirty(key, label);
    return () => clearDirty(key);
  }, [key, label, dirty]);
}
