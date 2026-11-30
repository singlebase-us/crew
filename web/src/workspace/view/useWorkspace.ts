// 工作区状态（WK1）：跟着地址栏走。hash 指向的内容由 `App` 换算成 `Content` 交进来，这里用模型的
// `follow` 算出下一份工作区。按 React 的「由 props 派生 state」写法在渲染时同步更新：hash 一变，
// 同一次渲染里画的就是新内容，不会先画一帧旧的。
//
// 布局写 cookie、分屏与标签页的意图随 WK2、WK3 加在这里。

import { useState } from "react";
import { type Content, EMPTY_WORKSPACE, follow, type Workspace } from "../model/sheets.ts";

export function useWorkspace(content: Content | null): Workspace {
  const signature = content === null ? "" : JSON.stringify(content);
  const [state, setState] = useState(() => ({ signature, ws: follow(EMPTY_WORKSPACE, content) }));
  if (state.signature === signature) return state.ws;
  const ws = follow(state.ws, content);
  setState({ signature, ws });
  return ws;
}
