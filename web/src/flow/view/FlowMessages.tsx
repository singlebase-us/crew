// 「不画」模式下的消息列表（PLAN §4.16 FL3）：图上不画消息线时，谁给谁发了几条仍然读得到，
// 键盘和读屏也能逐条读。稳定句柄 `#flow-msg-list li[data-from][data-to]`。只接收 props。

import type { FlowGraph } from "../model.ts";
import { useT } from "../../i18n/I18nProvider";
import { AGE_KEY, messageTitle, primary } from "./FlowCanvas";

export function FlowMessages({ flow }: { flow: FlowGraph }) {
  const t = useT();
  const byAddress = new Map(flow.nodes.map((n) => [n.address, primary(n)]));
  const label = (a: string) => byAddress.get(a) ?? a;
  const list = [...flow.messages].sort((a, b) => b.lastMs - a.lastMs || b.count - a.count);
  return (
    <ul id="flow-msg-list" className="flow-msg-list" aria-label={t("flow.msg_list_aria")}>
      {list.map((m) => (
        <li key={`${m.from}>${m.to}`} className={m.age} data-from={m.from} data-to={m.to} title={messageTitle(m, t, label)}>
          <span className="who">{label(m.from)}</span>
          <span className="arrow" aria-label={t("flow.arrow_aria")}>
            →
          </span>
          <span className="who">{label(m.to)}</span>
          <span className="count">{`×${m.count}`}</span>
          <span className="age">{t(AGE_KEY[m.age])}</span>
        </li>
      ))}
    </ul>
  );
}
