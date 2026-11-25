// 日志标签：最近的记忆变更与撤销（旧 web/app.js 的 renderLog / undoOp）。
//
// 撤销不是抹掉那条记录，而是再写一条新记录，所以列表每次都重读 `/memory/log`，
// 让「已撤销」与新的那一行自己出现。

import { useState } from "react";
import { explain } from "../api/client";
import { api } from "../api/endpoints";
import type { LogRecord } from "../api/types";
import { useAsync } from "../hooks";
import { useT } from "../i18n/I18nProvider";
import type { Key } from "../i18n/messages";
import { Modal, useConfirm } from "../shell/Dialog";
import { useToast } from "../shell/Toast";

export interface LogTabProps {
  /** 员工名（`detail.name`）。 */
  name: string;
  /** 撤销之后刷新详情里的记忆条数。 */
  onChanged?: () => void;
}

/** 与旧实现一致：只取最近 50 条。 */
const LOG_LIMIT = 50;

const ACTION_LABEL: Record<LogRecord["action"], Key> = {
  add: "memory.log_action_add",
  update: "memory.log_action_update",
  retire: "memory.log_action_retire",
  undo: "memory.log_action_undo",
};

function stamp(ts: string): string {
  return ts.replace("T", " ").slice(0, 19);
}

export function LogTab({ name, onChanged }: LogTabProps) {
  const t = useT();
  const toast = useToast();
  const [confirmEl, confirm] = useConfirm();
  const log = useAsync((signal) => api.memory.log(name, LOG_LIMIT, signal), `memory-log:${name}`);
  const [failure, setFailure] = useState<string | null>(null);

  const rows = [...(log.data ?? [])].reverse();

  const undo = async (row: LogRecord) => {
    const ok = await confirm({
      title: t("memory.undo_confirm_title"),
      message: t("memory.undo_confirm_message", {
        action: t(ACTION_LABEL[row.action]),
        id: row.id,
        op: row.op,
      }),
      okLabel: t("memory.undo_btn"),
      danger: true,
    });
    if (!ok) return;
    try {
      await api.memory.undo(name, row.op);
      toast({ text: t("memory.undo_done", { op: row.op }) });
      log.reload();
      onChanged?.();
    } catch (err) {
      const info = explain(err, t);
      setFailure(
        info.hint === ""
          ? info.message
          : t("common.error_with_hint", { message: info.message, hint: info.hint }),
      );
    }
  };

  if (log.error !== null) return <p className="finding err">{log.error}</p>;
  if (log.loading && log.data === null) return <p className="muted">{t("common.loading")}</p>;

  return (
    <>
      {rows.length === 0 ? (
        <p className="muted">{t("memory.log_empty")}</p>
      ) : (
        <>
          <p className="muted">{t("memory.log_recent", { limit: LOG_LIMIT })}</p>
          <table>
            <thead>
              <tr>
                <th>{t("memory.col_time_label")}</th>
                <th>{t("memory.col_by_label")}</th>
                <th>{t("memory.col_action_label")}</th>
                <th>{t("memory.col_text_label")}</th>
                <th />
              </tr>
            </thead>
            <tbody>
              {rows.map((row) => (
                <tr key={row.op}>
                  <td className="mono faint tags">{stamp(row.ts)}</td>
                  <td className="mono">{row.by}</td>
                  <td className="mono tags">
                    {t(ACTION_LABEL[row.action])} <span className="faint">{row.id}</span>
                  </td>
                  <td>
                    {(row.after ?? row.before)?.text ?? ""}
                    {row.undo_of === null ? null : (
                      <div className="faint mono">{t("memory.undo_of", { op: row.undo_of })}</div>
                    )}
                  </td>
                  <td className="tags">
                    {row.undone ? (
                      <span className="faint">{t("memory.undone")}</span>
                    ) : (
                      <button type="button" className="link" onClick={() => void undo(row)}>
                        {t("memory.undo_btn")}
                      </button>
                    )}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </>
      )}

      {failure === null ? null : (
        <Modal
          title={t("memory.undo_failed_title")}
          onClose={() => setFailure(null)}
          actions={
            <button type="button" className="btn primary" onClick={() => setFailure(null)}>
              {t("common.got_it_btn")}
            </button>
          }
        >
          <p className="finding err">{failure}</p>
        </Modal>
      )}

      {confirmEl}
    </>
  );
}
