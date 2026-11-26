// 协作图页（`#flow`，PLAN §4.16）：布局切换、铺满页面，图是主角；活动日志与其他终端收在图下方的
// 停靠栏里（默认收起，只露一行），加载与错误状态。
//
// 这里只管数据与骨架；节点、连线、日志条目、停靠栏、标记的样子在 `web/src/flow/view/*`（ui-designer）。
// 稳定句柄：`#flow`、`#flow-layout button[data-layout]`、`#flow-fullscreen`、`#flow-log`、`#flow-others`、
// `.flow-dock .dock-toggle`、`.flow-dock .dock-tab[data-tab]`。

import { useMemo, useState } from "react";

import { useFlow } from "../flow/useFlow";
import { useFullscreen } from "../flow/fullscreen";
import {
  DOCK_OPEN_KEY,
  DOCK_TAB_KEY,
  LAYOUT_KEY,
  LAYOUTS,
  MESSAGE_MODE_KEY,
  MESSAGE_MODES,
  layoutFlow,
  parseDockOpen,
  parseDockTab,
  parseLayout,
  parseMessageMode,
  type ActivityState,
  type DockTab,
  type LayoutName,
  type MessageMode,
} from "../flow/model.ts";
import { FlowCanvas, NODE_H, NODE_W } from "../flow/view/FlowCanvas";
import { FlowDock } from "../flow/view/FlowDock";
import { FlowMessages } from "../flow/view/FlowMessages";
import { FullscreenGlyph } from "../flow/view/FullscreenGlyph";
import type { Msg } from "../i18n/core";
import { useI18n } from "../i18n/I18nProvider";
import { FailureInline } from "../widgets/Failure";

const LAYOUT_KEY_OF: Record<LayoutName, Msg> = { tree: "Tree", stages: "Stages" };
const MODE_KEY_OF: Record<MessageMode, Msg> = { off: "Off", hover: "On hover", all: "All" };

/** 活动日志为空时的说明：按 activity 的状态分别写，加载中不能说成「未启用」。 */
const EMPTY_LOG: Record<ActivityState, Msg> = {
  loading: "Loading…",
  disabled: "The activity log is not enabled.",
  error: "Cannot read the activity log; see above for why.",
  ok: "No activity yet.",
};

function stored<T>(key: string, parse: (raw: string | null) => T): T {
  try {
    return parse(localStorage.getItem(key));
  } catch {
    return parse(null);
  }
}

function save(key: string, value: string): void {
  try {
    localStorage.setItem(key, value);
  } catch {
    // 隐私模式：不记住选择，不影响功能。
  }
}

export interface FlowPageProps {
  onOpenStaff: (staff: string) => void;
}

export function FlowPage({ onOpenStaff }: FlowPageProps) {
  const { t } = useI18n();
  const { flow, error, activityError, loading } = useFlow();
  const [layout, setLayout] = useState<LayoutName>(() => stored(LAYOUT_KEY, parseLayout));
  const [mode, setMode] = useState<MessageMode>(() => stored(MESSAGE_MODE_KEY, parseMessageMode));
  const [dockTab, setDockTab] = useState<DockTab>(() => stored(DOCK_TAB_KEY, parseDockTab));
  const [dockOpen, setDockOpen] = useState<boolean>(() => stored(DOCK_OPEN_KEY, parseDockOpen));
  const full = useFullscreen();
  const isFull = full.on;

  // 只有节点、父子和（阶段布局的）消息变了才重排；轮询回来同样的数据不重算。
  const nodes = flow?.nodes;
  const messages = flow?.messages;
  const shape = useMemo(
    () => (nodes === undefined || messages === undefined ? null : layoutFlow({ nodes, messages }, layout, { W: NODE_W, H: NODE_H })),
    [nodes, messages, layout],
  );

  const choose = (next: LayoutName) => {
    setLayout(next);
    save(LAYOUT_KEY, next);
  };
  const chooseMode = (next: MessageMode) => {
    setMode(next);
    save(MESSAGE_MODE_KEY, next);
  };
  const chooseTab = (next: DockTab) => {
    setDockTab(next);
    save(DOCK_TAB_KEY, next);
  };
  const toggleDock = () => {
    const next = !dockOpen;
    setDockOpen(next);
    save(DOCK_OPEN_KEY, next ? "1" : "0");
  };
  const fullLabel = t(isFull ? "Exit full screen" : "Full screen");

  return (
    <div id="flow" className={isFull ? "body full" : "body"}>
      <div className="flow-head">
        <h2>{t("Team flow")}</h2>
        <div id="flow-layout" role="group" aria-label={t("Layout")}>
          {LAYOUTS.map((name) => (
            <button
              key={name}
              type="button"
              className={name === layout ? "btn on" : "btn"}
              data-layout={name}
              aria-pressed={name === layout}
              onClick={() => choose(name)}
            >
              {t(LAYOUT_KEY_OF[name])}
            </button>
          ))}
        </div>
        <div id="flow-msg-mode" role="group" aria-label={t("Message links")}>
          <span className="lbl">{t("Message links")}</span>
          {MESSAGE_MODES.map((name) => (
            <button
              key={name}
              type="button"
              className={name === mode ? "btn on" : "btn"}
              data-mode={name}
              aria-pressed={name === mode}
              onClick={() => chooseMode(name)}
            >
              {t(MODE_KEY_OF[name])}
            </button>
          ))}
        </div>
        <button
          id="flow-fullscreen"
          type="button"
          className={isFull ? "btn on" : "btn"}
          aria-pressed={isFull}
          aria-label={fullLabel}
          title={t(isFull ? "Exit full screen (Esc)" : "Fill the page with the team flow; press Esc to exit")}
          onClick={full.toggle}
        >
          <FullscreenGlyph exit={isFull} />
          <span className="lbl">{fullLabel}</span>
        </button>
      </div>
      {error === null ? null : (
        <p className="banner" role="alert">
          {t(flow === null ? "Failed to read the team flow: " : "Failed to refresh the team flow, showing the previous data: ")}
          <FailureInline failure={error} />
        </p>
      )}
      <div className="flow-graph">
        {flow === null || shape === null ? (
          // 第一次就失败时原因已在上方横幅里，这里不再重复一句。
          loading ? (
            <p className="muted">{t("Loading…")}</p>
          ) : null
        ) : flow.nodes.length === 0 ? (
          <p className="muted">{t("No crew instance is on duty. After you start a staff member with crew run, this graph shows who assigns to whom.")}</p>
        ) : (
          <FlowCanvas flow={flow} shape={shape} onOpenStaff={onOpenStaff} mode={mode} fill={isFull} />
        )}
      </div>
      {flow !== null ? (
        <>
          <section className="flow-messages">
            {flow.activity === "disabled" ? <p className="muted">{t("Message links are not enabled.")}</p> : null}
            {activityError === null ? null : (
              <p className="muted">
                {t("Failed to read the message links: ")}
                <FailureInline failure={activityError} />
              </p>
            )}
            {flow.activity === "ok" ? (
              <p className="faint">
                {t(mode === "hover" ? "Hover a node (or focus it with Tab) to see its messages; the number is the recent message count (since crew serve started; on the first read only the tail of each session is read)." : "The number on each link is the recent message count (since crew serve started; on the first read only the tail of each session is read).")}
              </p>
            ) : null}
            {mode === "off" && flow.messages.length > 0 ? <FlowMessages flow={flow} /> : null}
          </section>
          <FlowDock flow={flow} tab={dockTab} open={dockOpen} emptyLog={EMPTY_LOG[flow.activity]} onTab={chooseTab} onToggle={toggleDock} />
        </>
      ) : null}
    </div>
  );
}
