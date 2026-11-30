// 在岗实例树的小算法（不依赖 React）：`Instances.tsx` 用它算折叠后的 `+N`。文案在这里只
// 给出 key + 参数，翻译留给渲染时做。

import type { InstanceNode } from "../api/types";
import type { Msg, Params } from "../i18n/core";

/** 这棵子树里一共几个实例（每个节点算一个）。 */
export function countInstances(nodes: InstanceNode[]): number {
  return nodes.reduce((sum, node) => sum + 1 + countInstances(node.children), 0);
}

/**
 * 结束失败的提示（toast）：服务端的 `message` 必有，`hint` 为空时省掉括号，免得出现空括注。
 */
export function stopFailure(explained: { message: string; hint: string }): {
  msg: Msg;
  params: Params;
} {
  return explained.hint === ""
    ? { msg: "Could not end the terminal: {message}", params: { message: explained.message } }
    : {
        msg: "Could not end the terminal: {message} (hint: {hint})",
        params: { message: explained.message, hint: explained.hint },
      };
}
