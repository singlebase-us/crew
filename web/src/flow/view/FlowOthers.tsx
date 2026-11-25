// 不进图的终端：挂在节点下的普通终端，以及「非 crew 启动」的 agent（违规提示，DESIGN 第 3 条）。
// 稳定句柄 `#flow-others .row[data-kind]`。只接收 props。

import type { FlowOther } from "../model.ts";

export interface FlowOthersProps {
  others: FlowOther[];
}

const NOT_CREW_HINT = "员工一律经 crew run 上岗；这个 agent 终端没有 crew 标签。也可能是在自己的终端里前台运行的 crew run（不经 hc）";

export function FlowOthers({ others }: FlowOthersProps) {
  return (
    <ul className="flow-others">
      {others.map((o) => {
        const bad = o.kind === "agent_not_crew";
        return (
          <li
            key={o.address}
            className={bad ? "row bad" : "row"}
            data-kind={o.kind}
            data-address={o.address}
            title={bad ? NOT_CREW_HINT : (o.where ?? o.address)}
          >
            <span className={bad ? "glyph st b" : "glyph"} aria-hidden="true">
              {bad ? "▲" : "▫"}
            </span>
            <span className="addr">{o.address}</span>
            <span className="name">{o.name ?? o.agent ?? "（未命名）"}</span>
            {bad ? (
              <span className="flow-tag warn">{`非 crew 启动 · ${o.agent ?? "?"}`}</span>
            ) : o.agent !== null ? (
              <span className="flow-tag">{o.agent}</span>
            ) : null}
            <span className="r">
              {o.where !== null ? <span className="where">{o.where}</span> : null}
              <span className="parent">{`↖ ${o.parent}`}</span>
            </span>
          </li>
        );
      })}
    </ul>
  );
}
