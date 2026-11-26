// 不进图的终端：挂在节点下的普通终端，以及「非 crew 启动」的 agent（违规提示，DESIGN 第 3 条）。
// 稳定句柄 `#flow-others .row[data-kind]`。只接收 props。

import type { FlowOther } from "../model.ts";
import { useT } from "../../i18n/I18nProvider";

export interface FlowOthersProps {
  others: FlowOther[];
}

export function FlowOthers({ others }: FlowOthersProps) {
  const t = useT();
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
            title={bad ? t("Staff members always start via crew run; this agent terminal has no crew label. It may also be crew run running in the foreground in its own terminal (not via hc).") : (o.where ?? o.address)}
          >
            <span className={bad ? "glyph st b" : "glyph"} aria-hidden="true">
              {bad ? "▲" : "▫"}
            </span>
            <span className="addr">{o.address}</span>
            <span className="name">{o.name ?? o.agent ?? t("(unnamed)")}</span>
            {bad ? (
              <span className="flow-tag warn">{t("not started by crew · {agent}", { agent: o.agent ?? "?" })}</span>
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
