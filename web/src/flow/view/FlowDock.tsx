// 图下方的停靠栏：「其他终端」一页，默认收起（图是主角）。
//
// 收起时只占一行：标题带计数，「非 crew 启动」的 agent 有几个就在这里带警告图标 + n，收起也看得到
// 违规。展开后是终端列表，高度封顶、内部滚动。列表一直在 DOM 里（收起时 `hidden`），稳定句柄
// `#flow-others .row[data-kind]` 不随展开状态变。只接收 props。

import { TriangleExclamationPoint } from "lucide-react";
import type { FlowGraph } from "../model.ts";
import { useT } from "../../i18n/I18nProvider";
import { FlowOthers } from "./FlowOthers";

export interface FlowDockProps {
  flow: FlowGraph;
  open: boolean;
  onToggle: () => void;
}

export function FlowDock({ flow, open, onToggle }: FlowDockProps) {
  const t = useT();
  const bad = flow.others?.filter((o) => o.kind === "agent_not_crew").length ?? 0;
  const count = flow.others === null ? "?" : String(flow.others.length);
  return (
    <section className={open ? "flow-dock open" : "flow-dock"}>
      <div className="dock-bar">
        <div className="dock-title" id="flow-dock-others">
          <span className="lbl">{t("Other terminals")}</span>
          <span className="n">{count}</span>
          {bad > 0 ? (
            <span className="bad" title={t(["{n} agent not started by crew", "{n} agents not started by crew"], { n: bad })}>
              <TriangleExclamationPoint size={11} aria-hidden="true" />{" "}
              {bad}
            </span>
          ) : null}
        </div>
        <button
          type="button"
          className="btn dock-toggle"
          aria-expanded={open}
          aria-controls="flow-others"
          onClick={onToggle}
        >
          <span className="chev" aria-hidden="true" />
          {t(open ? "Collapse" : "Expand")}
        </button>
      </div>
      <div id="flow-others" className="dock-panel" role="region" aria-label={t("Other terminals")} hidden={!open}>
        {flow.others === null ? (
          <p className="muted">{t("Cannot read all terminals (hc ls --all failed), so this is unknown for now.")}</p>
        ) : flow.others.length === 0 ? (
          <p className="muted">{t("No other terminals are attached to the nodes.")}</p>
        ) : (
          <FlowOthers others={flow.others} nodes={flow.nodes} />
        )}
      </div>
    </section>
  );
}
