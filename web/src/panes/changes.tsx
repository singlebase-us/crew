// 一个实例 worktree 的改动（crew-rs#327，ADR 0011 §3.9）：整页内容，全工作区最多一页（`contentKey` 是 `changes`）。

import { ChangesPage } from "../pages/ChangesPage";
import { type Content, contentKey } from "../workspace/model/sheets";
import type { PaneKind } from "../workspace/registry";
import { usePaneDeps } from "./deps";

function ChangesContent({ content }: { content: Extract<Content, { kind: "changes" }> }) {
  const { changes } = usePaneDeps();
  return (
    <ChangesPage
      address={content.address}
      name={changes.label(content.address) ?? content.name ?? content.address}
      pick={content.pick}
      opened={content}
    />
  );
}

export const changesPane: PaneKind<"changes"> = {
  kind: "changes",
  placement: "sheet",
  key: contentKey,
  // 按地址作 React key：这一页换成另一个 agent 时整页重新挂载——重新取数据、滚动回顶、折叠状态重置（用户 2026-12-09）。
  // 同一个 agent 再打开一次（带不同的定位）不重挂，由页面按 `opened` 定位。
  render: (content) => <ChangesContent key={content.address} content={content} />,
};
