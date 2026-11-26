// 活动日志（FL2）：时间倒序，一行一条，连续相同的折叠成 `×N`。稳定句柄 `#flow-log .entry`。
//
// 只接收 props；时间格式、字形、颜色在这里和 app.css 的 flow 段。

import type { FlowLogEntry } from "../model.ts";
import { fmtDateTime } from "../../i18n/core";
import type { Key } from "../../i18n/messages";
import { useI18n } from "../../i18n/I18nProvider";

export interface FlowLogProps {
  log: FlowLogEntry[];
  /** 停靠栏收起时露出的最新一条：同一种行样式，但不在 `#flow-log` 里，不算进 `.entry` 句柄。 */
  peek?: boolean;
}

/** 动作字形：工具 `›`、发出 `→`、收到 `←`。 */
const KIND_GLYPH: Record<FlowLogEntry["kind"], string> = { tool: "›", send: "→", recv: "←" };
const KIND_KEY: Record<FlowLogEntry["kind"], Key> = { tool: "flow.log_kind_tool", send: "flow.log_kind_send", recv: "flow.log_kind_recv" };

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

export function FlowLog({ log, peek = false }: FlowLogProps) {
  const { lang, t } = useI18n();
  return (
    <ol className={peek ? "flow-log peek" : "flow-log"}>
      {log.map((entry, i) => {
        const kind = t(KIND_KEY[entry.kind]);
        return (
          <li
            key={`${entry.address}:${entry.tsMs}:${i}`}
            className={peek ? "peek-entry" : "entry"}
            data-address={entry.address}
            data-kind={entry.kind}
            title={t(entry.repeat > 1 ? "flow.log_entry_title_repeat" : "flow.log_entry_title", {
              time: fmtDateTime(lang, entry.tsMs),
              address: entry.address,
              kind,
              n: entry.repeat,
            })}
          >
            <span className="ts">{clock(entry.tsMs)}</span>
            <span className="who">{entry.address}</span>
            <span className="kind" role="img" aria-label={kind}>
              {KIND_GLYPH[entry.kind]}
            </span>
            <span className="what">
              <Body entry={entry} />
            </span>
            {entry.repeat > 1 ? <span className="rep">{`×${entry.repeat}`}</span> : <span className="rep none" />}
          </li>
        );
      })}
    </ol>
  );
}
