// 结束一个终端（PLAN §4.23 第 16 项，`POST /api/terminals/<地址>/kill`）。
//
// 左栏的行和协作图的节点共用这一个动作：不弹确认（用户 2026-11-30 12:34：直接退出就好），
// 成功一条提示 + 通知调用方刷新；失败用常驻错误提示显示 message 与 hint，不吞错。
// `ended` 是这次会一起结束的地址（子树），调用方拿它判断正开着的终端页要不要离开。

import { useCallback } from "react";
import { explain } from "../api/client";
import { api } from "../api/endpoints";
import { useLang, useT } from "../i18n/I18nProvider";
import { stopFailure } from "./instTree";
import { useToast } from "./Toast";

export function useEndTerminal(
  onEnded: (ended: readonly string[]) => void,
): (address: string, ended: readonly string[], spoken: string) => Promise<void> {
  const t = useT();
  const lang = useLang();
  const notify = useToast();
  return useCallback(
    async (address: string, ended: readonly string[], spoken: string) => {
      try {
        await api.terminal.kill(address);
        notify({ text: t("Ended terminal {name}", { name: spoken }) });
        onEnded(ended);
      } catch (err) {
        const problem = stopFailure(explain(err, t, lang));
        notify({ text: t(problem.msg, problem.params), error: true });
      }
    },
    [notify, t, lang, onEnded],
  );
}
