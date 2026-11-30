// 终端：分屏面板里的内容。xterm 与连接归 `term/session`，这里只把面板环境（聚焦）交给 `TermPane`。

import { TermPane } from "../term/TermPane";
import { contentKey } from "../workspace/model/sheets";
import type { PaneEnv, PaneKind } from "../workspace/registry";
import { usePaneDeps } from "./deps";

function TermContent({ address, env }: { address: string; env: PaneEnv }) {
  const { term } = usePaneDeps();
  return <TermPane address={address} label={term.label(address)} uiTheme={term.uiTheme} focused={env.focused} />;
}

export const termPane: PaneKind<"term"> = {
  kind: "term",
  placement: "pane",
  key: contentKey,
  render: (content, env) => <TermContent address={content.address} env={env} />,
};
