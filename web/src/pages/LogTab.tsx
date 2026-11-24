// 日志标签（PLAN §4.7）：记忆操作日志，可以按条撤销。第 1 阶段由 fe-dev（A）实现。

import { Placeholder } from "./Placeholder";

export function LogTab() {
  return (
    <Placeholder
      title="日志"
      owner="fe-dev（A）"
      summary="谁在什么时候改了哪条记忆（before / after），以及按条撤销。"
      endpoints={["/api/staff/<name>/memory/log?n="]}
    />
  );
}
