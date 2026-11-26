// 图下方的停靠栏：「活动」「其他终端」两页，默认收起（图是主角）。
//
// 收起时只占一行：两个页签带计数，右侧露出最新一条活动；「非 crew 启动」的 agent 有几个，
// 页签上始终带 `▲ n`，收起也看得到违规。展开后是当前页的列表，高度封顶、内部滚动。
// 两页的列表一直在 DOM 里（不在当前页或收起时 `hidden`），稳定句柄 `#flow-log .entry`、
// `#flow-others .row[data-kind]` 不随展开状态变。只接收 props。

import type { DockTab, FlowGraph } from "../model.ts";
import type { Msg } from "../../i18n/core";
import { useT } from "../../i18n/I18nProvider";
import { FlowLog } from "./FlowLog";
import { FlowOthers } from "./FlowOthers";

export interface FlowDockProps {
  flow: FlowGraph;
  tab: DockTab;
  open: boolean;
  /** 活动日志为空时的说明（按 activity 状态，由页面给出）。 */
  emptyLog: Msg;
  onTab: (tab: DockTab) => void;
  onToggle: () => void;
}

const TAB_KEY: Record<DockTab, Msg> = { log: "Activity", others: "Other terminals" };

export function FlowDock({ flow, tab, open, emptyLog, onTab, onToggle }: FlowDockProps) {
  const t = useT();
  const bad = flow.others?.filter((o) => o.kind === "agent_not_crew").length ?? 0;
  const count: Record<DockTab, string> = {
    log: String(flow.log.length),
    others: flow.others === null ? "?" : String(flow.others.length),
  };
  const latest = flow.log.slice(0, 1);
  // 点页签：选中并展开；点已展开的当前页签就收起（和右侧按钮一样）。
  const pick = (next: DockTab) => {
    if (next === tab && open) onToggle();
    else {
      onTab(next);
      if (!open) onToggle();
    }
  };
  return (
    <section className={open ? "flow-dock open" : "flow-dock"}>
      <div className="dock-bar">
        <div className="dock-tabs" role="tablist" aria-label={t("Activity and other terminals")}>
          {(["log", "others"] as const).map((name) => (
            <button
              key={name}
              type="button"
              role="tab"
              id={`flow-dock-${name}`}
              className="dock-tab"
              data-tab={name}
              aria-selected={name === tab}
              aria-controls={name === "log" ? "flow-log" : "flow-others"}
              onClick={() => pick(name)}
            >
              <span className="lbl">{t(TAB_KEY[name])}</span>
              <span className="n">{count[name]}</span>
              {name === "others" && bad > 0 ? (
                <span className="bad" title={t(["{n} agent not started by crew", "{n} agents not started by crew"], { n: bad })}>
                  <span aria-hidden="true">▲ </span>
                  {bad}
                </span>
              ) : null}
            </button>
          ))}
        </div>
        {/* 收起时露出最新一条活动；没有活动就显示为什么没有。 */}
        <div className="dock-peek" hidden={open}>
          {latest.length > 0 ? <FlowLog log={latest} peek /> : <span className="faint">{t(emptyLog)}</span>}
        </div>
        <button
          type="button"
          className="btn dock-toggle"
          aria-expanded={open}
          aria-controls="flow-log flow-others"
          onClick={onToggle}
        >
          <span className="chev" aria-hidden="true" />
          {t(open ? "Collapse" : "Expand")}
        </button>
      </div>
      <div id="flow-log" className="dock-panel" role="tabpanel" aria-label={t("Activity log")} hidden={!open || tab !== "log"}>
        {flow.log.length === 0 ? <p className="muted">{t(emptyLog)}</p> : <FlowLog log={flow.log} />}
      </div>
      <div id="flow-others" className="dock-panel" role="tabpanel" aria-label={t("Other terminals")} hidden={!open || tab !== "others"}>
        {flow.others === null ? (
          <p className="muted">{t("Cannot read all terminals (hc ls --all failed), so this is unknown for now.")}</p>
        ) : flow.others.length === 0 ? (
          <p className="muted">{t("No other terminals are attached to the nodes.")}</p>
        ) : (
          <FlowOthers others={flow.others} />
        )}
      </div>
    </section>
  );
}
