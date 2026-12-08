// 在岗实例树的小算法（不依赖 React）。文案在这里只给出 key + 参数，翻译留给渲染时做。

import type { Msg, Params } from "../i18n/core";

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
