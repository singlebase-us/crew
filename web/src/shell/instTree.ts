// 在岗实例树的小算法（不依赖 React）：`Instances.tsx` 用它算折叠后的 `+N`，以及组头确认框
// 里的「会连带结束几个实例」。文案在这里只给出 key + 参数，翻译留给渲染时做。

import type { InstanceNode } from "../api/types";
import type { Msg, Params } from "../i18n/core";

/** 这棵子树里一共几个实例（每个节点算一个）。 */
export function countInstances(nodes: InstanceNode[]): number {
  return nodes.reduce((sum, node) => sum + 1 + countInstances(node.children), 0);
}

/**
 * 结束组头的确认文案（用户 2026-11-30 追加）：hc 默认 `die_with_parent`，结束上级终端会连带
 * 结束它下面的实例，所以只有组头弹确认，员工实例行点了就退。
 */
export function groupStopMessage(instances: number): { msg: Msg; params: Params } {
  return {
    msg: [
      "hc ends child terminals with their parent, so the staff instance listed under it ends too.",
      "hc ends child terminals with their parent, so the {n} staff instances listed under it end too.",
    ],
    params: { n: instances },
  };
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
