// 协作图页（`#flow`，PLAN §4.16）：布局切换，图、活动日志、其他终端三块，加载与错误状态。
//
// 这里只管数据与骨架；节点、连线、日志条目、标记的样子在 `web/src/flow/view/*`（ui-designer）。
// 稳定句柄：`#flow`、`#flow-layout button[data-layout]`、`#flow-log`、`#flow-others`。

import { useMemo, useState } from "react";
import { describe } from "../api/client";
import { useFlow } from "../flow/useFlow";
import {
  LAYOUT_KEY,
  LAYOUTS,
  MESSAGE_MODE_KEY,
  MESSAGE_MODES,
  layoutFlow,
  parseLayout,
  parseMessageMode,
  type ActivityState,
  type LayoutName,
  type MessageMode,
} from "../flow/model.ts";
import { FlowCanvas, NODE_H, NODE_W } from "../flow/view/FlowCanvas";
import { FlowLog } from "../flow/view/FlowLog";
import { FlowMessages } from "../flow/view/FlowMessages";
import { FlowOthers } from "../flow/view/FlowOthers";
import type { Key } from "../i18n/messages";
import { useI18n } from "../i18n/I18nProvider";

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
  const { lang, t } = useI18n();
  const { flow, error, activityError, loading } = useFlow();
  // 轮询失败存的是原始错误，这里才按当前语言展开：切语言后横幅跟着变（review-w A3）。
  const errorText = error === null ? null : describe(error, t, lang);
  const activityErrorText = activityError === null ? null : describe(activityError, t, lang);
  const [layout, setLayout] = useState<LayoutName>(() => stored(LAYOUT_KEY, parseLayout));
  const [mode, setMode] = useState<MessageMode>(() => stored(MESSAGE_MODE_KEY, parseMessageMode));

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

  return (
    <div id="flow" className="body">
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
      {errorText !== null ? (
        <p className="banner" role="alert">
          {flow === null
            ? t("flow.banner_read_failed", { error: errorText })
            : t("flow.banner_refresh_failed", { error: errorText })}
        </p>
      ) : null}
      <div className="flow-graph">
        {flow === null || shape === null ? (
          // 第一次就失败时原因已在上方横幅里，这里不再重复一句。
          loading ? (
            <p className="muted">{t("common.loading")}</p>
          ) : null
        ) : flow.nodes.length === 0 ? (
          <p className="muted">{t("flow.empty_graph")}</p>
        ) : (
          <FlowCanvas flow={flow} shape={shape} onOpenStaff={onOpenStaff} mode={mode} />
        )}
      </div>
      {flow !== null ? (
        <>
          <section className="flow-messages">
            {flow.activity === "disabled" ? <p className="muted">{t("flow.msg_hidden_disabled")}</p> : null}
            {activityErrorText !== null ? (
              <p className="muted">{t("flow.error_messages_read_failed", { error: activityErrorText })}</p>
            ) : null}
            {flow.activity === "ok" ? (
              <p className="faint">
                {t(mode === "hover" ? "flow.msg_hint_hover" : "flow.msg_hint_all")}
              </p>
            ) : null}
            {mode === "off" && flow.messages.length > 0 ? <FlowMessages flow={flow} /> : null}
          </section>
          <section id="flow-log" aria-label={t("flow.activity_aria")}>
            <h2>{t("flow.log_heading")}</h2>
            {flow.log.length === 0 ? (
              <p className="muted">{t(EMPTY_LOG[flow.activity])}</p>
            ) : (
              <FlowLog log={flow.log} />
            )}
          </section>
          <section id="flow-others" aria-label={t("flow.others_heading")}>
            <h2>{t("flow.others_heading")}</h2>
            {flow.others === null ? (
              <p className="muted">{t("flow.others_unknown")}</p>
            ) : flow.others.length === 0 ? (
              <p className="muted">{t("flow.empty_others")}</p>
            ) : (
              <FlowOthers others={flow.others} />
            )}
          </section>
        </>
      ) : null}
    </div>
  );
}
