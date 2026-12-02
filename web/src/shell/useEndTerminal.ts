// 结束一个终端（PLAN §4.23 第 16 项，`POST /api/terminals/<地址>/kill`）。
//
// 左栏的行和协作图的节点共用这一个动作：不弹确认（用户 2026-11-30 12:34：直接退出就好），
// 成功时也不弹提示（用户 2026-11-30，追加 B：界面上看得见的变化就是行/节点没了），
// 只通知调用方刷新；失败用常驻错误提示显示 message 与 hint，不吞错。
// `ended` 是这次会一起结束的地址（子树），调用方拿它判断正开着的终端页要不要离开。
//
// 乐观退出（用户 2026-11-30）：点下去先在 `ending` 里记下这些地址，同一帧就从左栏和协作图
// 消失，kill 在后台跑；失败再放出来并弹常驻错误提示。

import { useCallback, useLayoutEffect, useRef } from "react";
import { explain } from "../api/client";
import { api } from "../api/endpoints";
import { useLang, useT } from "../i18n/I18nProvider";
import { stopFailure } from "./instTree";
import { endRequest } from "./pendingEnd";
import { useToast } from "./Toast";
import type { Ending } from "./useOptimisticEnds";

export function useEndTerminal(
  ending: Ending,
  onEnded: (ended: readonly string[]) => void,
): (address: string, ended: readonly string[]) => Promise<void> {
  const t = useT();
  const lang = useLang();
  const notify = useToast();
  const { begin, fail } = ending;
  // 「正在结束」集合取此刻的（左栏、面板、协作图各有一份这个 hook，点得快时回调还是上一次渲染建的）。
  const pending = useRef(ending.pending);
  useLayoutEffect(() => {
    pending.current = ending.pending;
  });
  return useCallback(
    async (address: string, ended: readonly string[]) => {
      // 已经在结束了：不再发 kill（`endRequest`）。`ended` 按约定含 address；兜底再补一次，保证点的那一行自己也藏起来。
      const hidden = endRequest(pending.current, address, ended);
      if (hidden === null) return;
      begin(hidden);
      try {
        await api.terminal.kill(address);
        onEnded(ended);
      } catch (err) {
        fail(hidden);
        const problem = stopFailure(explain(err, t, lang));
        notify({ text: t(problem.msg, problem.params), error: true });
      }
    },
    [begin, fail, notify, t, lang, onEnded],
  );
}
