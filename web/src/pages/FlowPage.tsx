// 协作图页（`#flow`，PLAN §4.16）：布局切换，图、活动日志、其他终端三块，加载与错误状态。
//
// 这里只管数据与骨架；节点、连线、日志条目、标记的样子在 `web/src/flow/view/*`（ui-designer）。
// 稳定句柄：`#flow`、`#flow-layout button[data-layout]`、`#flow-log`、`#flow-others`。

import { useMemo, useState } from "react";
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

const LAYOUT_LABEL: Record<LayoutName, string> = { tree: "树", stages: "阶段" };
const MODE_LABEL: Record<MessageMode, string> = { off: "不画", hover: "悬停时", all: "全部" };

/** 活动日志为空时的说明：按 activity 的状态分别写，加载中不能说成「未启用」。 */
const EMPTY_LOG: Record<ActivityState, string> = {
  loading: "加载中…",
  disabled: "活动日志未启用。",
  error: "读不到活动日志，原因见上方。",
  ok: "还没有活动。",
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
  const { flow, error, activityError, loading } = useFlow();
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
      <h2>协作图</h2>
      <div id="flow-layout" role="group" aria-label="布局">
        {LAYOUTS.map((name) => (
          <button
            key={name}
            type="button"
            className={name === layout ? "btn on" : "btn"}
            data-layout={name}
            aria-pressed={name === layout}
            onClick={() => choose(name)}
          >
            {LAYOUT_LABEL[name]}
          </button>
        ))}
      </div>
      <div id="flow-msg-mode" role="group" aria-label="消息线">
        <span className="lbl">消息线</span>
        {MESSAGE_MODES.map((name) => (
          <button
            key={name}
            type="button"
            className={name === mode ? "btn on" : "btn"}
            data-mode={name}
            aria-pressed={name === mode}
            onClick={() => chooseMode(name)}
          >
            {MODE_LABEL[name]}
          </button>
        ))}
      </div>
      {error !== null ? (
        <p className="banner" role="alert">
          {flow === null ? `读取协作图失败：${error}` : `刷新协作图失败，显示的是上一次的数据：${error}`}
        </p>
      ) : null}
      <div className="flow-graph">
        {flow === null || shape === null ? (
          // 第一次就失败时原因已在上方横幅里，这里不再重复一句。
          loading ? (
            <p className="muted">加载中…</p>
          ) : null
        ) : flow.nodes.length === 0 ? (
          <p className="muted">没有在岗的 crew 实例。用 crew run 让员工上岗后，这里会画出谁派给谁。</p>
        ) : (
          <FlowCanvas flow={flow} shape={shape} onOpenStaff={onOpenStaff} mode={mode} />
        )}
      </div>
      {flow !== null ? (
        <>
          <section className="flow-messages">
            {flow.activity === "disabled" ? <p className="muted">消息连线未启用</p> : null}
            {activityError !== null ? <p className="muted">{`读取消息连线失败：${activityError}`}</p> : null}
            {flow.activity === "ok" ? (
              <p className="faint">
                {mode === "hover"
                  ? "把鼠标移到节点上（或用 Tab 聚焦）看它的消息；数字是最近的消息次数（crew serve 启动以来，首次只读每个会话的尾部）。"
                  : "连线上的数字是最近的消息次数（crew serve 启动以来，首次只读每个会话的尾部）。"}
              </p>
            ) : null}
            {mode === "off" && flow.messages.length > 0 ? <FlowMessages flow={flow} /> : null}
          </section>
          <section id="flow-log" aria-label="活动日志">
            <h2>活动</h2>
            {flow.log.length === 0 ? (
              <p className="muted">{EMPTY_LOG[flow.activity]}</p>
            ) : (
              <FlowLog log={flow.log} />
            )}
          </section>
          <section id="flow-others" aria-label="其他终端">
            <h2>其他终端</h2>
            {flow.others === null ? (
              <p className="muted">读不到全部终端（hc ls --all 失败），这里暂时未知。</p>
            ) : flow.others.length === 0 ? (
              <p className="muted">没有挂在节点下的其他终端。</p>
            ) : (
              <FlowOthers others={flow.others} />
            )}
          </section>
        </>
      ) : null}
    </div>
  );
}
