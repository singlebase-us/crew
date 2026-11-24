// 记忆标签（PLAN §4.7）。第 1 阶段由 fe-dev（A）实现。
//
// 要接的接口：GET/POST /api/staff/<name>/memory、PUT/DELETE /api/staff/<name>/memory/<id>、
// POST /api/staff/<name>/memory/undo；限额从 /api/meta 的 limits 拿。
// 稳定句柄：`main .mem-add input[placeholder^="一句话"]`（verify-crew 用它新增一条记忆）。

import type { StaffDetail } from "../api/types";
import { Placeholder } from "./Placeholder";

export function MemoryTab({ detail }: { detail: StaffDetail }) {
  return (
    <Placeholder
      title={`记忆 ${detail.memory_entries}`}
      owner="fe-dev（A）"
      summary="记忆的增删改、撤销、按项目过滤，以及条目数 / 字数的限额提示。"
      endpoints={["/api/staff/<name>/memory", "/api/staff/<name>/memory/undo"]}
    />
  );
}
