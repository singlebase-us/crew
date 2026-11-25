// 不进图的终端：最简结构（无装饰），视觉由 ui-designer 替换。稳定句柄 `#flow-others .row[data-kind]`。

import type { FlowOther } from "../model.ts";

export interface FlowOthersProps {
  others: FlowOther[];
}

export function FlowOthers({ others }: FlowOthersProps) {
  return (
    <ul>
      {others.map((o) => (
        <li
          key={o.address}
          className="row"
          data-kind={o.kind}
          data-address={o.address}
          title={o.kind === "agent_not_crew" ? "员工一律经 crew run 上岗；也可能是前台 crew run（不经 hc）" : (o.where ?? "")}
        >
          <span className="mono">{o.address}</span> {o.name ?? o.agent ?? ""}
          {o.kind === "agent_not_crew" ? ` ▲ 非 crew 启动（${o.agent ?? "?"}）` : ""}
          <span className="r faint">{`父 ${o.parent}`}</span>
        </li>
      ))}
    </ul>
  );
}
