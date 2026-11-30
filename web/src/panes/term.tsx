// 终端：分屏面板里的内容。xterm 与连接归 `term/session`；这里把面板环境（聚焦、可见、格子）交给
// `TermPane`，并在内容离开工作区模型时结束会话（`dispose`，PLAN §4.26、架构评审 W1）。

import { termSessions } from "../term/session/TermSessions";
import { TermPane } from "../term/TermPane";
import { contentKey } from "../workspace/model/sheets";
import type { PaneEnv, PaneKind } from "../workspace/registry";
import { usePaneDeps } from "./deps";

function TermContent({ address, env }: { address: string; env: PaneEnv }) {
  const { term } = usePaneDeps();
  return (
    <TermPane
      address={address}
      label={term.label(address)}
      uiTheme={term.uiTheme}
      focused={env.focused}
      visible={env.visible}
      slot={env.paneId}
    />
  );
}

export const termPane: PaneKind<"term"> = {
  kind: "term",
  placement: "pane",
  key: contentKey,
  render: (content, env) => <TermContent address={content.address} env={env} />,
  dispose: (content) => termSessions.release(content.address),
};
