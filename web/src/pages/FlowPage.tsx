// 协作图页（`#flow`，PLAN §4.16）：布局切换、全屏，图是主角；活动日志与其他终端收在图下方的
// 停靠栏里（默认收起，只露一行），加载与错误状态。
//
// 这里只管数据与骨架；节点、连线、日志条目、停靠栏、标记的样子在 `web/src/flow/view/*`（ui-designer）。
// 稳定句柄：`#flow`、`#flow-layout button[data-layout]`、`#flow-fullscreen`、`#flow-log`、`#flow-others`、
// `.flow-dock .dock-toggle`、`.flow-dock .dock-tab[data-tab]`。

import { useMemo, useRef, useState } from "react";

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
import type { Key } from "../i18n/messages";
import { useI18n } from "../i18n/I18nProvider";
import { FailureInline } from "../widgets/Failure";

const LAYOUT_KEY_OF: Record<LayoutName, Key> = { tree: "flow.layout_tree_btn", stages: "flow.layout_stages_btn" };
const MODE_KEY_OF: Record<MessageMode, Key> = { off: "flow.mode_off_btn", hover: "flow.mode_hover_btn", all: "flow.mode_all_btn" };

/** 活动日志为空时的说明：按 activity 的状态分别写，加载中不能说成「未启用」。 */
const EMPTY_LOG: Record<ActivityState, Key> = {
  loading: "common.loading",
  disabled: "flow.empty_log_disabled",
  error: "flow.empty_log_error",
  ok: "flow.empty_log_ok",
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
  const pageRef = useRef<HTMLDivElement>(null);
  const full = useFullscreen(pageRef);
  const isFull = full.mode !== "off";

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
  const fullLabel = t(isFull ? "flow.fullscreen_exit_btn" : "flow.fullscreen_btn");

  return (
    <div id="flow" ref={pageRef} className={isFull ? `body full ${full.mode}` : "body"}>
      <div className="flow-head">
        <h2>{t("flow.page_title")}</h2>
        <div id="flow-layout" role="group" aria-label={t("flow.layout_aria")}>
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
        <div id="flow-msg-mode" role="group" aria-label={t("flow.mode_label")}>
          <span className="lbl">{t("flow.mode_label")}</span>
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
          title={t(isFull ? "flow.fullscreen_exit_title" : "flow.fullscreen_title")}
          onClick={full.toggle}
        >
          <FullscreenGlyph exit={isFull} />
          <span className="lbl">{fullLabel}</span>
        </button>
      </div>
      {error === null ? null : (
        <p className="banner" role="alert">
          {t(flow === null ? "flow.banner_read_failed" : "flow.banner_refresh_failed")}
          <FailureInline failure={error} />
        </p>
      )}
      <div className="flow-graph">
        {flow === null || shape === null ? (
          // 第一次就失败时原因已在上方横幅里，这里不再重复一句。
          loading ? (
            <p className="muted">{t("common.loading")}</p>
          ) : null
        ) : flow.nodes.length === 0 ? (
          <p className="muted">{t("flow.empty_graph")}</p>
        ) : (
          <FlowCanvas flow={flow} shape={shape} onOpenStaff={onOpenStaff} mode={mode} fill={isFull} />
        )}
      </div>
      {flow !== null ? (
        <>
          <section className="flow-messages">
            {flow.activity === "disabled" ? <p className="muted">{t("flow.msg_hidden_disabled")}</p> : null}
            {activityError === null ? null : (
              <p className="muted">
                {t("flow.error_messages_read_failed")}
                <FailureInline failure={activityError} />
              </p>
            )}
            {flow.activity === "ok" ? (
              <p className="faint">
                {t(mode === "hover" ? "flow.msg_hint_hover" : "flow.msg_hint_all")}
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
