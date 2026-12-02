// 程序自己退出时右下角的提示（PLAN §4.26 交互模型 v2 X1）：只有退出码非零才弹，约 5 秒后自动消失；
// 退出码 0、不知道退出码（停放时靠轮询发现的、握手被拒才知道的）都不弹。用户自己结束的（右键「退出」、
// 关 shell 格）也不弹，那由调用方判断。

import type { Msg, Params } from "../i18n/core.ts";

/** 提示停留多久（毫秒）。 */
export const EXIT_NOTICE_MS = 5000;

/** 要弹的提示文案；不弹时为 `null`。`name` 是给人看的名字（DESIGN 第 24 条）。 */
export function exitNotice(name: string, exitCode: number | null): { msg: Msg; params: Params } | null {
  if (exitCode === null || exitCode === 0) return null;
  return { msg: "{name} exited (exit code {code})", params: { name, code: String(exitCode) } };
}
