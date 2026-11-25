// 活动日志：最简结构（无装饰），视觉由 ui-designer 替换。稳定句柄 `#flow-log .entry`。

import type { FlowLogEntry } from "../model.ts";

export interface FlowLogProps {
  log: FlowLogEntry[];
}

function what(entry: FlowLogEntry): string {
  switch (entry.kind) {
    case "tool":
      return entry.hint === null ? (entry.tool ?? "") : `${entry.tool ?? ""} ${entry.hint}`;
    case "send":
      return `→ ${entry.peer ?? "?"}`;
    case "recv":
      return `← ${entry.peer ?? "?"}`;
  }
}

export function FlowLog({ log }: FlowLogProps) {
  return (
    <ul>
      {log.map((entry, i) => (
        <li key={`${entry.address}:${entry.tsMs}:${i}`} className="entry" data-address={entry.address} data-kind={entry.kind}>
          <span className="mono">{new Date(entry.tsMs).toLocaleTimeString()}</span>{" "}
          <span className="mono">{entry.address}</span> {what(entry)}
          {entry.repeat > 1 ? ` ×${entry.repeat}` : ""}
        </li>
      ))}
    </ul>
  );
}
