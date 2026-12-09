// 程序自己退出时右下角的提示（PLAN §4.26 交互模型 v2 X1）：只有退出码非零才弹，约 5 秒后自动消失；
// 退出码 0、不知道退出码（停放时靠轮询发现的、握手被拒才知道的）都不弹。用户自己结束的（右键「退出」、
// 关 shell 格）也不弹，那由调用方判断。网页新开的 shell 自己退出同样不弹（用户 2026-12-09）；在它里面
// 前台 `crew run` 的员工崩掉算员工实例，由调用方按在岗集合区分后照弹。

import type { Msg, Params } from "../i18n/core.ts";

/** 提示停留多久（毫秒）。 */
export const EXIT_NOTICE_MS = 5000;

/**
 * 要弹的提示文案；不弹时为 `null`。`name` 是给人看的名字（DESIGN 第 24 条）。
 * `pageShell` 是这个地址是不是网页新开的 shell（`/api/instances` 的 `shells`）：shell 自己退出不弹。
 */
export function exitNotice(
  name: string,
  exitCode: number | null,
  pageShell: boolean,
): { msg: Msg; params: Params } | null {
  if (pageShell || exitCode === null || exitCode === 0) return null;
  return { msg: "{name} exited (exit code {code})", params: { name, code: String(exitCode) } };
}
