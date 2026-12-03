// 终端：分屏面板里的内容。xterm 与连接归 `term/session`；这里把面板环境（聚焦、可见、格子）交给
// `TermPane`，并在内容离开工作区模型时结束会话（`dispose`，PLAN §4.26、架构评审 W1）。
//
// 终端自己结束了（会话的 `onEnded`）就告诉 `App`（`deps.term.ended`），由它移除格子、按退出码决定要不要
// 弹提示（§4.26 交互模型 v2 X1）。标题栏的目录（V3）有三个时机：终端自己报的 OSC（`onCwd`）、「提交了一行」
// （`onSubmitted`）与「接上了」（`onAttached`），都经 `deps.term` 交给 `useLiveCwd`。
//
// 恢复布局时（§4.26「布局持久化」）：在岗列表第一次回来之前不握手（还不知道这个地址在不在）；按名也接不回
// 的地址由 `App` 直接去掉这一格（X3），不会渲染到这里。

import { useEffect, useRef } from "react";
import { useT } from "../i18n/I18nProvider";
import { useToast } from "../shell/Toast";
import { termSessions } from "../term/session/TermSessions";
import { TermPane } from "../term/TermPane";
import { contentKey } from "../workspace/model/sheets";
import type { PaneEnv, PaneKind } from "../workspace/registry";
import { usePaneDeps } from "./deps";

function TermContent({ address, env }: { address: string; env: PaneEnv }) {
  const t = useT();
  const notify = useToast();
  const { term } = usePaneDeps();
  const title = term.titleOf(address);
  const titleKey = JSON.stringify(title);
  const { setTitle, setActions } = env;
  useEffect(() => {
    setTitle(title);
    // 按内容（`titleKey`）决定要不要再交一次：`title` 每次渲染都是新对象。
  }, [titleKey]);
  // 标题栏右键的「退出」：和左栏行、协作图节点的「退出」是同一个动作（不确认，§4.23 第 16 项）。
  const { end, ended, cwdReported, lineSubmitted, reattached } = term;
  useEffect(() => {
    setActions([{ id: "stop", label: "End terminal", danger: true, run: () => end(address) }]);
  }, [address, end]);
  useEffect(() => termSessions.onEnded(address, (exitCode) => ended(address, exitCode)), [address, ended]);
  // 目录（V3）：终端报的当场换；回车 150 ms 后读一次；重连上了焦点格立刻读一次。
  useEffect(() => termSessions.onCwd(address, (cwd) => cwdReported(address, cwd)), [address, cwdReported]);
  useEffect(() => termSessions.onSubmitted(address, () => lineSubmitted(address)), [address, lineSubmitted]);
  useEffect(() => termSessions.onAttached(address, () => reattached(address)), [address, reattached]);
  // 预览标签（用户 2026-12-02）：真发了键给 hc 就转常驻。`env` 每次渲染都是新对象，用 ref 读最新的；
  // 订阅只跟地址走（格子换终端时重订）。
  const envRef = useRef(env);
  envRef.current = env;
  useEffect(() => termSessions.onTyped(address, () => envRef.current.commitPreview()), [address]);

  if (!term.ready) return <div className="term-page" />;
  return (
    <TermPane
      address={address}
      label={term.label(address)}
      uiTheme={term.uiTheme}
      focused={env.focused}
      visible={env.visible}
      slot={env.paneId}
      onClipboardError={(action) =>
        notify({
          text: action === "copy" ? t("Could not copy to the clipboard") : t("Could not read the clipboard"),
          error: true,
        })
      }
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
