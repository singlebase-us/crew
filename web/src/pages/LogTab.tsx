// 日志标签：最近的记忆变更与撤销（旧 web/app.js 的 renderLog / undoOp）。
//
// 撤销不是抹掉那条记录，而是再写一条新记录，所以列表每次都重读 `/memory/log`，
// 让「已撤销」与新的那一行自己出现。

import { useState } from "react";
import type { Deferred } from "../api/client";
import { api } from "../api/endpoints";
import type { LogRecord } from "../api/types";
import { useAsync } from "../hooks";
import { useT } from "../i18n/I18nProvider";
import type { Msg } from "../i18n/core";
import { FailureText } from "../widgets/Failure";
import { Modal, useConfirm } from "../shell/Dialog";
import { useToast } from "../shell/Toast";

export interface LogTabProps {
  /** 员工名（`detail.name`）。 */
  name: string;
  /** 撤销之后刷新详情里的记忆条数。必填：之前漏传就是头部不刷新的 bug（review-tw）。 */
  onChanged: () => void;
}

/** 与旧实现一致：只取最近 50 条。 */
const LOG_LIMIT = 50;

const ACTION_LABEL: Record<LogRecord["action"], Msg> = {
  add: "Added",
  update: "Updated",
  retire: "Retired",
  undo: "Undone",
};

function stamp(ts: string): string {
  return ts.replace("T", " ").slice(0, 19);
}

export function LogTab({ name, onChanged }: LogTabProps) {
  const t = useT();
  const toast = useToast();
  const [confirmEl, confirm] = useConfirm();
  const log = useAsync((signal) => api.memory.log(name, LOG_LIMIT, signal), `memory-log:${name}`);
  const [failure, setFailure] = useState<Deferred | null>(null);

  const rows = [...(log.data ?? [])].reverse();

  const undo = async (row: LogRecord) => {
    const ok = await confirm({
      title: t("Undo this change"),
      message: t("Undo \"{action} {id}\" ({op})?", {
        action: t(ACTION_LABEL[row.action]),
        id: row.id,
        op: row.op,
      }),
      okLabel: t("Undo"),
      danger: true,
    });
    if (!ok) return;
    try {
      await api.memory.undo(name, row.op);
      toast({ text: t("Undid {op}", { op: row.op }) });
      log.reload();
      onChanged();
    } catch (err) {
      // 存原始错误，弹层里按当时的语言展开（和其它失败提示一样走 FailureText）。
      setFailure({ err });
    }
  };

  if (log.error !== null) return <FailureText failure={log.error} />;
  if (log.loading && log.data === null) return <p className="muted">{t("Loading…")}</p>;

  return (
    <>
      {rows.length === 0 ? (
        <p className="muted">{t("No memory changes yet.")}</p>
      ) : (
        <>
          <p className="muted">{t(["The latest {n} entry, newest first. Undo adds a new log record.", "The latest {n} entries, newest first. Undo adds a new log record."], { n: LOG_LIMIT })}</p>
          <table>
            <thead>
              <tr>
                <th>{t("Time")}</th>
                <th>{t("By")}</th>
                <th>{t("Action")}</th>
                <th>{t("Text")}</th>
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
                      <div className="faint mono">{t("undo of {op}", { op: row.undo_of })}</div>
                    )}
                  </td>
                  <td className="tags">
                    {row.undone ? (
                      <span className="faint">{t("Undone")}</span>
                    ) : (
                      <button type="button" className="link" onClick={() => void undo(row)}>
                        {t("Undo")}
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
          title={t("Undo failed")}
          onClose={() => setFailure(null)}
          actions={
            <button type="button" className="btn primary" onClick={() => setFailure(null)}>
              {t("Got it")}
            </button>
          }
        >
          <FailureText failure={failure} />
        </Modal>
      )}

      {confirmEl}
    </>
  );
}
