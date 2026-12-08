// 不进图的终端：挂在节点下的普通终端，以及「非 crew 启动」的 agent（违规提示，DESIGN 第 3 条）。
// 稳定句柄 `#flow-others .row[data-kind]`。只接收 props。

import { TriangleExclamationPoint } from "lucide-react";
import { spoken } from "../label.ts";
import type { FlowNode, FlowOther } from "../model.ts";
import { useT } from "../../i18n/I18nProvider";

export interface FlowOthersProps {
  others: FlowOther[];
  /** 图上的节点：父终端按名字显示（DESIGN 第 24 条），地址留在悬浮提示里。 */
  nodes: FlowNode[];
}

export function FlowOthers({ others, nodes }: FlowOthersProps) {
  const t = useT();
  const byAddress = new Map(nodes.map((n) => [n.address, n]));
  const parentName = (address: string) => {
    const node = byAddress.get(address);
    return (node === undefined ? null : spoken(node)) ?? t("(unnamed)");
  };
  return (
    <ul className="flow-others">
      {others.map((o) => {
        const bad = o.kind === "agent_not_crew";
        // 地址不进正文（DESIGN 第 24 条）：和 where 一起放在悬浮提示的最后一行。
        const place = [o.where, o.address].filter((p) => p !== null && p !== "").join(" · ");
        return (
          <li
            key={o.address}
            className={bad ? "row bad" : "row"}
            data-kind={o.kind}
            data-address={o.address}
            title={bad ? t("Staff members always start via crew run; this agent terminal has no crew label. It may also be crew run running in the foreground in its own terminal (not via hc).") + "\n" + place : place}
          >
            <span className={bad ? "glyph st b" : "glyph"} aria-hidden="true">
              {bad ? <TriangleExclamationPoint size={11} /> : "▫"}
            </span>
            <span className="name">{o.name ?? o.agent ?? t("(unnamed)")}</span>
            {bad ? (
              <span className="flow-tag warn">{t("not started by crew · {agent}", { agent: o.agent ?? "?" })}</span>
            ) : o.agent !== null ? (
              <span className="flow-tag">{o.agent}</span>
            ) : null}
            <span className="r">
              {o.where !== null ? <span className="where">{o.where}</span> : null}
              <span className="parent" title={o.parent}>{`↖ ${parentName(o.parent)}`}</span>
            </span>
          </li>
        );
      })}
    </ul>
  );
}
