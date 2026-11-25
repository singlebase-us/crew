// 协作图页（`#flow`，PLAN §4.16）：布局切换，图、活动日志、其他终端三块，加载与错误状态。
//
// 这里只管数据与骨架；节点、连线、日志条目、标记的样子在 `web/src/flow/view/*`（ui-designer）。
// 稳定句柄：`#flow`、`#flow-layout button[data-layout]`、`#flow-log`、`#flow-others`。

import { useEffect, useMemo, useRef, useState } from "react";
import { useFlow } from "../flow/useFlow";
import {
  LAYOUT_KEY,
  LAYOUTS,
  layoutFlow,
  parseLayout,
  type ActivityState,
  type LayoutName,
} from "../flow/model.ts";
import { FlowCanvas, NODE_H, NODE_W } from "../flow/view/FlowCanvas";
import { FlowLog } from "../flow/view/FlowLog";
import { FlowOthers } from "../flow/view/FlowOthers";

const LAYOUT_LABEL: Record<LayoutName, string> = { tree: "树", stages: "阶段" };

/** 活动日志为空时的说明：按 activity 的状态分别写，加载中不能说成「未启用」。 */
const EMPTY_LOG: Record<ActivityState, string> = {
  loading: "加载中…",
  disabled: "活动日志未启用。",
  error: "读不到活动日志，原因见上方。",
  ok: "还没有活动。",
};

/** 还没量到容器宽度时的默认可用宽度。 */
const DEFAULT_ROOM = 720;

function storedLayout(): LayoutName {
  try {
    return parseLayout(localStorage.getItem(LAYOUT_KEY));
  } catch {
    return "tree";
  }
}

function saveLayout(layout: LayoutName): void {
  try {
    localStorage.setItem(LAYOUT_KEY, layout);
  } catch {
    // 隐私模式：不记住选择，不影响功能。
  }
}

export interface FlowPageProps {
  onOpenStaff: (staff: string) => void;
}

export function FlowPage({ onOpenStaff }: FlowPageProps) {
  const { flow, error, activityError, loading } = useFlow();
  const [layout, setLayout] = useState<LayoutName>(storedLayout);

  // 列距按可用宽度摊开：量图所在容器的宽度，窗口缩放时跟着变。
  const boxRef = useRef<HTMLDivElement>(null);
  const [room, setRoom] = useState(DEFAULT_ROOM);
  useEffect(() => {
    const box = boxRef.current;
    if (box === null) return;
    const measure = () => setRoom(Math.max(NODE_W, Math.floor(box.clientWidth)));
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(box);
    return () => observer.disconnect();
  }, []);

  const shape = useMemo(
    () => (flow === null ? null : layoutFlow(flow, layout, { room, W: NODE_W, H: NODE_H })),
    [flow, layout, room],
  );

  const choose = (next: LayoutName) => {
    setLayout(next);
    saveLayout(next);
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
      {error !== null ? (
        <p className="banner" role="alert">
          {flow === null ? `读取协作图失败：${error}` : `刷新协作图失败，显示的是上一次的数据：${error}`}
        </p>
      ) : null}
      <div className="flow-graph" ref={boxRef}>
        {flow === null || shape === null ? (
          // 第一次就失败时原因已在上方横幅里，这里不再重复一句。
          loading ? (
            <p className="muted">加载中…</p>
          ) : null
        ) : flow.nodes.length === 0 ? (
          <p className="muted">没有在岗的 crew 实例。用 crew run 让员工上岗后，这里会画出谁派给谁。</p>
        ) : (
          <FlowCanvas flow={flow} shape={shape} onOpenStaff={onOpenStaff} />
        )}
      </div>
      {flow !== null ? (
        <>
          <section className="flow-messages">
            {flow.activity === "disabled" ? <p className="muted">消息连线未启用</p> : null}
            {activityError !== null ? <p className="muted">{`读取消息连线失败：${activityError}`}</p> : null}
            {flow.activity === "ok" ? (
              <p className="faint">
                连线上的数字是最近的消息次数（crew serve 启动以来，首次只读每个会话的尾部）。
              </p>
            ) : null}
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
