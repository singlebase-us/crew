// 活动日志（FL2）：时间倒序，一行一条，连续相同的折叠成 `×N`。稳定句柄 `#flow-log .entry`。
//
// 只接收 props；时间格式、字形、颜色在这里和 app.css 的 flow 段。

import type { FlowLogEntry } from "../model.ts";

export interface FlowLogProps {
  log: FlowLogEntry[];
}

/** 动作字形：工具 `›`、发出 `→`、收到 `←`。 */
const KIND_GLYPH: Record<FlowLogEntry["kind"], string> = { tool: "›", send: "→", recv: "←" };
const KIND_TEXT: Record<FlowLogEntry["kind"], string> = { tool: "工具", send: "发出", recv: "收到" };

function clock(ms: number): string {
  const d = new Date(ms);
  const two = (n: number) => String(n).padStart(2, "0");
  return `${two(d.getHours())}:${two(d.getMinutes())}:${two(d.getSeconds())}`;
}

function Body({ entry }: { entry: FlowLogEntry }) {
  if (entry.kind === "tool") {
    return (
      <>
        <span className="tool">{entry.tool ?? "?"}</span>
        {entry.hint !== null ? <span className="hint">{entry.hint}</span> : null}
      </>
    );
  }
  const peer = entry.peer ?? "?";
  return (
    <>
      <span className="peer">{peer}</span>
      {entry.kind === "send" && entry.peerAddress !== null && entry.peerAddress !== peer ? (
        <span className="hint">{entry.peerAddress}</span>
      ) : null}
    </>
  );
}

export function FlowLog({ log }: FlowLogProps) {
  return (
    <ol className="flow-log">
      {log.map((entry, i) => (
        <li
          key={`${entry.address}:${entry.tsMs}:${i}`}
          className="entry"
          data-address={entry.address}
          data-kind={entry.kind}
          title={`${new Date(entry.tsMs).toLocaleString()} · ${entry.address} ${KIND_TEXT[entry.kind]}${entry.repeat > 1 ? `，连续 ${entry.repeat} 次` : ""}`}
        >
          <span className="ts">{clock(entry.tsMs)}</span>
          <span className="who">{entry.address}</span>
          <span className="kind" role="img" aria-label={KIND_TEXT[entry.kind]}>
            {KIND_GLYPH[entry.kind]}
          </span>
          <span className="what">
            <Body entry={entry} />
          </span>
          {entry.repeat > 1 ? <span className="rep">{`×${entry.repeat}`}</span> : <span className="rep none" />}
        </li>
      ))}
    </ol>
  );
}
