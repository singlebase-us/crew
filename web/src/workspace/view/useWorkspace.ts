// 工作区状态：跟着地址栏走（WK1 的桥，阶段 B 换成左栏直接发意图、hash 只做镜像）。hash 指向的内容由
// `App` 换算成 `Content` 交进来，这里用模型的 `follow` 算出下一份工作区。按 React 的「由 props 派生
// state」写法在渲染时同步更新：hash 一变，同一次渲染里画的就是新内容，不会先画一帧旧的。
//
// 会话的生命周期由模型驱动（PLAN §4.26，架构评审 W1）：每次提交之后比较上一份和这一份工作区，从模型里
// 消失的内容交给它的 `PaneKind.dispose`。放在 effect 里，所以在子组件（面板）的 effect 之后跑：同一个
// 格子换终端时，新会话先挂上、接手 xterm，旧会话才被结束。

import { useEffect, useRef, useState } from "react";
import { type Content, EMPTY_WORKSPACE, follow, removedContents, type Workspace } from "../model/sheets.ts";
import { paneDispose } from "../registry.ts";

export function useWorkspace(content: Content | null): Workspace {
  const signature = content === null ? "" : JSON.stringify(content);
  const [state, setState] = useState(() => ({ signature, ws: follow(EMPTY_WORKSPACE, content) }));
  const ws = state.signature === signature ? state.ws : follow(state.ws, content);
  if (state.signature !== signature) setState({ signature, ws });

  const committed = useRef<Workspace>(EMPTY_WORKSPACE);
  useEffect(() => {
    const before = committed.current;
    committed.current = ws;
    for (const gone of removedContents(before, ws)) paneDispose(gone);
  }, [ws]);

  return ws;
}
