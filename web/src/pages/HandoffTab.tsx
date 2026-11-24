// 交接标签（PLAN §4.10）：编辑、清空、409 冲突与差异。第 1 阶段由 fe-dev-2（B）实现。
//
// 稳定句柄：`.cm-content`（编辑器）、`#save-btn`（保存）。`#save-btn` 只在可编辑时出现，
// 所以阶段 0 的只读档案页里没有它。

import type { StaffDetail } from "../api/types";
import { Placeholder } from "./Placeholder";

export function HandoffTab({ detail }: { detail: StaffDetail }) {
  return (
    <Placeholder
      title={detail.handoff ? "交接" : "交接（无）"}
      owner="fe-dev-2（B）"
      summary="交接的编辑与保存、清空（旧内容留 .prev.md）、If-Match 冲突处理与差异对比。"
      endpoints={["/api/staff/<name>/docs/handoff"]}
    />
  );
}
