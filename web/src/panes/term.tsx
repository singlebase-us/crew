// 终端：分屏面板里的内容。xterm 与连接归 `term/session`；这里把面板环境（聚焦、可见、格子）交给
// `TermPane`，并在内容离开工作区模型时结束会话（`dispose`，PLAN §4.26、架构评审 W1）。
//
// 终端自己结束了（会话的 `onEnded`）就告诉 `App`（`deps.term.ended`），由它移除格子、按退出码决定要不要
// 弹提示（§4.26 交互模型 v2 X1）。恢复布局时（§4.26「布局持久化」）：在岗列表第一次回来之前不握手（还不
// 知道这个地址在不在）；按名也接不回的地址由 `App` 直接去掉这一格（X3），不会渲染到这里。

import { useEffect } from "react";
import { termSessions } from "../term/session/TermSessions";
import { TermPane } from "../term/TermPane";
import { contentKey } from "../workspace/model/sheets";
import type { PaneEnv, PaneKind } from "../workspace/registry";
import { usePaneDeps } from "./deps";

function TermContent({ address, env }: { address: string; env: PaneEnv }) {
  const { term } = usePaneDeps();
  const title = term.titleOf(address);
  const titleKey = JSON.stringify(title);
  const { setTitle, setActions } = env;
  useEffect(() => {
    setTitle(title);
    // 按内容（`titleKey`）决定要不要再交一次：`title` 每次渲染都是新对象。
  }, [titleKey]);
  // 标题栏右键的「退出」：和左栏行、协作图节点的「退出」是同一个动作（不确认，§4.23 第 16 项）。
  const { end, ended } = term;
  useEffect(() => {
    setActions([{ id: "stop", label: "End terminal", danger: true, run: () => end(address) }]);
  }, [address, end]);
  useEffect(() => termSessions.onEnded(address, (exitCode) => ended(address, exitCode)), [address, ended]);

  if (!term.ready) return <div className="term-page" />;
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
