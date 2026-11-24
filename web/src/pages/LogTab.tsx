// 日志标签：最近的记忆变更与撤销（旧 web/app.js 的 renderLog / undoOp）。
//
// 撤销不是抹掉那条记录，而是再写一条新记录，所以列表每次都重读 `/memory/log`，
// 让「已撤销」与新的那一行自己出现。

import { useState } from "react";
import { explain } from "../api/client";
import { api } from "../api/endpoints";
import type { LogRecord } from "../api/types";
import { useAsync } from "../hooks";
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

const ACTION_LABEL: Record<LogRecord["action"], string> = {
  add: "新增",
  update: "修改",
  retire: "退役",
  undo: "撤销",
};

function stamp(ts: string): string {
  return ts.replace("T", " ").slice(0, 19);
}

export function LogTab({ name, onChanged }: LogTabProps) {
  const toast = useToast();
  const [confirmEl, confirm] = useConfirm();
  const log = useAsync((signal) => api.memory.log(name, LOG_LIMIT, signal), `memory-log:${name}`);
  const [failure, setFailure] = useState<string | null>(null);

  const rows = [...(log.data ?? [])].reverse();

  const undo = async (row: LogRecord) => {
    const ok = await confirm({
      title: "撤销这次修改",
      message: `撤销 ${ACTION_LABEL[row.action]} ${row.id}（${row.op}）？`,
      okLabel: "撤销",
      danger: true,
    });
    if (!ok) return;
    try {
      await api.memory.undo(name, row.op);
      toast({ text: `已撤销 ${row.op}` });
      log.reload();
      onChanged?.();
    } catch (err) {
      const info = explain(err);
      setFailure(info.hint === "" ? info.message : `${info.message}（提示：${info.hint}）`);
    }
  };

  if (log.error !== null) return <p className="finding err">{log.error}</p>;
  if (log.loading && log.data === null) return <p className="muted">加载中…</p>;

  return (
    <>
      {rows.length === 0 ? (
        <p className="muted">还没有记忆变更。</p>
      ) : (
        <>
          <p className="muted">{`最近 ${LOG_LIMIT} 条，新的在上。撤销会生成一条新的日志记录。`}</p>
          <table>
            <thead>
              <tr>
                <th>时间</th>
                <th>谁</th>
                <th>操作</th>
                <th>内容</th>
                <th />
              </tr>
            </thead>
            <tbody>
              {rows.map((row) => (
                <tr key={row.op}>
                  <td className="mono faint tags">{stamp(row.ts)}</td>
                  <td className="mono">{row.by}</td>
                  <td className="mono tags">
                    {ACTION_LABEL[row.action]} <span className="faint">{row.id}</span>
                  </td>
                  <td>
                    {(row.after ?? row.before)?.text ?? ""}
                    {row.undo_of === null ? null : (
                      <div className="faint mono">{`撤销 ${row.undo_of}`}</div>
                    )}
                  </td>
                  <td className="tags">
                    {row.undone ? (
                      <span className="faint">已撤销</span>
                    ) : (
                      <button type="button" className="link" onClick={() => void undo(row)}>
                        撤销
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
          title="撤销失败"
          onClose={() => setFailure(null)}
          actions={
            <button type="button" className="btn primary" onClick={() => setFailure(null)}>
              知道了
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
