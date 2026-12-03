// 改一个实例 / 组头 / 网页 shell 的显示名（`crew.alias` label，`POST /api/terminals/<地址>/alias`）。
//
// 和结束终端（`useEndTerminal`）一样是网页里的写操作：成功时只通知调用方重读在岗列表，失败用常驻
// 错误提示显示 message 与 hint，不吞错。输入框的交互（回车提交、Esc 取消、清空回默认）在
// `Instances.tsx`；文本怎么变成 label 值、要不要发请求在 `alias.ts`（纯函数，`make web-test` 里测），
// 所以这里收的已经是规范化后的值：`null` = 删掉 label、回到实例名。

import { useCallback } from "react";
import { explain } from "../api/client";
import { api } from "../api/endpoints";
import { useLang, useT } from "../i18n/I18nProvider";
import { aliasFailure } from "./alias";
import { useToast } from "./Toast";

export function useAliasTerminal(onAliased: () => void): (address: string, alias: string | null) => Promise<void> {
  const t = useT();
  const lang = useLang();
  const notify = useToast();
  return useCallback(
    async (address: string, alias: string | null) => {
      try {
        await api.terminal.setAlias(address, alias);
        onAliased();
      } catch (err) {
        const problem = aliasFailure(explain(err, t, lang));
        notify({ text: t(problem.msg, problem.params), error: true });
      }
    },
    [notify, t, lang, onAliased],
  );
}
