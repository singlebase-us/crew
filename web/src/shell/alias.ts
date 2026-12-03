// 左栏实例改名（`crew.alias` label，`crew alias`）的纯逻辑：输入框文本怎么变成 label 值、
// 失败怎么说。纯函数，不引 React；`make web-test` 里测。

import type { Msg, Params } from "../i18n/core";

/** 显示名上限，与服务端 `src/hc/instances.rs` 的 `ALIAS_MAX_CHARS` 一致：输入框据此限长。 */
export const ALIAS_MAX = 40;

/**
 * 输入框提交的文本 → label 值：去掉首尾空白；空白就是删掉 label，回到实例名（`crew alias --clear`
 * 的语义）。服务端还会再规范化一次，这里只让「回车提交空框」等于恢复默认。
 */
export function aliasDraft(text: string): string | null {
  const trimmed = text.trim();
  return trimmed === "" ? null : trimmed;
}

/** 提交时该不该发请求：`keep` 是「内容与打开时一样」，一个字节都不写。 */
export type AliasChange = { readonly kind: "keep" } | { readonly kind: "write"; readonly alias: string | null };

/**
 * 打开时这一行已有的显示名（`null` = 还没起过名）与输入框里的文字 → 要不要写、写什么。
 *
 * 改名框的初值是已有显示名或空、`placeholder` 是现在显示的名字（照标签页重命名，PLAN §4.26），
 * 所以「打开后什么都没改就回车 / 点别处」必须等于取消：否则双击改名会被指针点击带走的焦点顺手
 * 提交一次，把实例名写成显示名（评审 R-1 / R-2）。
 */
export function aliasChange(before: string | null | undefined, text: string): AliasChange {
  const alias = aliasDraft(text);
  return alias === (before ?? null) ? { kind: "keep" } : { kind: "write", alias };
}

/** 改名失败的提示（toast）：写法和 `stopFailure` 一致，服务端给了 `hint` 才接在后面。 */
export function aliasFailure(explained: { message: string; hint: string }): {
  msg: Msg;
  params: Params;
} {
  return explained.hint === ""
    ? { msg: "Could not rename the instance: {message}", params: { message: explained.message } }
    : {
        msg: "Could not rename the instance: {message} (hint: {hint})",
        params: { message: explained.message, hint: explained.hint },
      };
}
