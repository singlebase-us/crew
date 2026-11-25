// 记忆标签：新增 / 修改 / 退役，以及「被别处改过」时的重新载入提示（PLAN §4.9、旧 web/app.js）。
//
// 记忆条目走 `/api/staff/<name>/memory`，与 `crew mem` 命令同一套读写；列表里的 `injected`
// 表示这条在当前项目会不会注入，标签一栏据此显示「本目录不注入」。

import { useState, type ReactNode } from "react";
import { HttpError, explain } from "../api/client";
import { api } from "../api/endpoints";
import type { MemoryRow, Meta, NewMemory } from "../api/types";
import { useAsync } from "../hooks";
import { Modal, useConfirm } from "../shell/Dialog";
import { useToast } from "../shell/Toast";
import { useDirty } from "../widgets/dirty";

export interface MemoryTabProps {
  /** 员工名（`detail.name`）。 */
  name: string;
  /** `meta.limits` 与 `meta.project.root` 的来源；没拉到 meta 时用默认上限。 */
  meta: Meta | null;
  /** 记忆增删改之后刷新详情（头部「记忆 N 条 / M 字」）。 */
  onChanged?: () => void;
}

/** 与 `src/memory/mod.rs` 的默认上限一致；meta 拉到时以 meta 为准。 */
const DEFAULT_LIMITS = { entry: 300, total: 6000, entries: 40 };

function chars(text: string): number {
  return Array.from(text).length;
}

interface Notice {
  title: string;
  message: string;
  hint: string;
  /** true：按钮是「重新载入」；false：按钮是「知道了」。 */
  reload: boolean;
}

export function MemoryTab({ name, meta, onChanged }: MemoryTabProps) {
  const toast = useToast();
  const [confirmEl, confirm] = useConfirm();
  const memory = useAsync((signal) => api.memory.list(name, signal), `memory:${name}`);
  const [msg, setMsg] = useState<string | null>(null);
  const [notice, setNotice] = useState<Notice | null>(null);
  const [editing, setEditing] = useState<{ id: string; base: string } | null>(null);
  const [editText, setEditText] = useState("");
  const [editMsg, setEditMsg] = useState<string | null>(null);

  const [text, setText] = useState("");
  const [onlyProject, setOnlyProject] = useState(false);
  const [until, setUntil] = useState("");
  const [source, setSource] = useState("");
  const [pinned, setPinned] = useState(false);

  const limits = {
    entry: meta?.limits.memory_entry_chars ?? DEFAULT_LIMITS.entry,
    total: meta?.limits.memory_total_chars ?? DEFAULT_LIMITS.total,
    entries: meta?.limits.memory_entries ?? DEFAULT_LIMITS.entries,
  };
  const rows = memory.data ?? [];
  const used = rows.reduce((sum, row) => sum + chars(row.text), 0);
  const full = rows.length >= limits.entries || used >= limits.total;
  const addOver = chars(text.trim()) > limits.entry;

  // 编辑弹层里的改动也要能挡住切员工（档案编辑器在 DocPane 里自己登记）。
  useDirty(
    `memory:${name}:${editing === null ? "" : editing.id}`,
    editing === null ? "记忆" : `记忆 ${editing.id}`,
    editing !== null && editText !== editing.base,
  );

  const refresh = () => {
    memory.reload();
    onChanged?.();
  };

  const describe = (err: unknown): string => {
    const info = explain(err);
    return info.hint === "" ? info.message : `${info.message}（提示：${info.hint}）`;
  };

  const conflictNotice = (title: string, err: HttpError): Notice => ({
    title,
    message: err.message,
    hint: "重新载入后再改。",
    reload: true,
  });

  const add = async () => {
    const trimmed = text.trim();
    if (trimmed === "") {
      setMsg("先写一句话，再点「添加」。");
      return;
    }
    const body: NewMemory = { text: trimmed };
    if (onlyProject && meta !== null) body.project = meta.project.root;
    if (until !== "") body.until = until;
    if (source.trim() !== "") body.source = source.trim();
    if (pinned) body.pinned = true;
    try {
      const reply = await api.memory.add(name, body);
      toast({ text: `已新增记忆 ${reply.data.id}` });
      setText("");
      setUntil("");
      setSource("");
      setPinned(false);
      setOnlyProject(false);
      setMsg(null);
      refresh();
    } catch (err) {
      setMsg(describe(err));
    }
  };

  const startEdit = (row: MemoryRow) => {
    setEditing({ id: row.id, base: row.text });
    setEditText(row.text);
    setEditMsg(null);
  };

  const saveEdit = async () => {
    if (editing === null) return;
    const trimmed = editText.trim();
    if (trimmed === "") {
      setEditMsg("内容不能为空；想删掉就用「退役」。");
      return;
    }
    try {
      await api.memory.update(name, editing.id, trimmed, editing.base);
      toast({ text: `已修改记忆 ${editing.id}` });
      setEditing(null);
      setMsg(null);
      refresh();
    } catch (err) {
      if (err instanceof HttpError && err.conflict) {
        setEditing(null);
        setNotice(conflictNotice("记忆已被别处修改", err));
        return;
      }
      setEditMsg(describe(err));
    }
  };

  const retire = async (row: MemoryRow) => {
    const ok = await confirm({
      title: `退役记忆 ${row.id}`,
      message: `「${row.text}」会从记忆里删掉；日志保留原文，可以在「日志」里撤销。`,
      okLabel: "退役",
      danger: true,
    });
    if (!ok) return;
    try {
      await api.memory.retire(name, row.id, row.text);
      toast({ text: `已退役记忆 ${row.id}` });
      setMsg(null);
      refresh();
    } catch (err) {
      if (err instanceof HttpError && err.conflict) {
        setNotice(conflictNotice("记忆已被别处修改", err));
        return;
      }
      setNotice({ title: "退役失败", message: describe(err), hint: "", reload: false });
    }
  };

  const dialogActions: ReactNode = (
    <button
      type="button"
      className="btn primary"
      onClick={() => {
        const reload = notice?.reload === true;
        setNotice(null);
        if (reload) memory.reload();
      }}
    >
      {notice?.reload === true ? "重新载入" : "知道了"}
    </button>
  );

  return (
    <>
      <div className="mem-add">
        <div className="line">
          <input
            className="text"
            type="text"
            value={text}
            placeholder="一句话：跨任务仍成立、能改变以后做法的经验"
            aria-label="新的记忆"
            onChange={(event) => setText(event.target.value)}
            onKeyDown={(event) => {
              if (event.key === "Enter" && !event.nativeEvent.isComposing) {
                event.preventDefault();
                void add();
              }
            }}
          />
          <span className={addOver ? "count over" : "count"} title={addOver ? `超过单条上限 ${limits.entry} 字，保存会被拒绝` : undefined}>
            {`${chars(text.trim())} / ${limits.entry}`}
          </span>
          <button type="button" className="btn primary" onClick={() => void add()}>
            添加
          </button>
        </div>
        <div className="line opts">
          <label>
            <input
              type="checkbox"
              checked={onlyProject}
              onChange={(event) => setOnlyProject(event.target.checked)}
            />{" "}
            只在当前项目注入
          </label>
          <label>
            到期{" "}
            <input
              className="text short"
              type="date"
              value={until}
              onChange={(event) => setUntil(event.target.value)}
            />
          </label>
          <input
            className="text short"
            type="text"
            value={source}
            placeholder="来源（可选）"
            aria-label="来源"
            onChange={(event) => setSource(event.target.value)}
          />
          <label>
            <input
              type="checkbox"
              checked={pinned}
              onChange={(event) => setPinned(event.target.checked)}
            />{" "}
            pinned
          </label>
        </div>
        <div className={full ? "faint over" : "faint"}>
          {`共 ${rows.length} / ${limits.entries} 条，${used} / ${limits.total} 字`}
          {full ? "：已到上限，先退役旧条目再加" : ""}
        </div>
        <div id="mem-msg">
          {msg === null ? null : <p className="finding err">{msg}</p>}
          {memory.error === null ? null : <p className="finding err">{memory.error}</p>}
        </div>
      </div>

      {memory.loading && rows.length === 0 ? (
        <p className="muted">加载中…</p>
      ) : rows.length === 0 ? (
        <p className="muted">没有记忆条目。</p>
      ) : (
        <table>
          <thead>
            <tr>
              <th>id</th>
              <th>内容</th>
              <th />
              <th />
            </tr>
          </thead>
          <tbody>
            {rows.map((row) => (
              <tr key={row.id}>
                <td className="mono faint">{row.id}</td>
                <td>
                  {row.text}
                  {row.source === "" ? null : <div className="faint">{row.source}</div>}
                  {row.project === null ? null : (
                    <div className="mono faint">{`项目 ${row.project}`}</div>
                  )}
                </td>
                <td className="faint tags">{memoryTags(row)}</td>
                <td className="tags">
                  <button type="button" className="link" onClick={() => startEdit(row)}>
                    编辑
                  </button>{" "}
                  <button type="button" className="link danger" onClick={() => void retire(row)}>
                    退役
                  </button>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      )}

      {editing !== null ? (
        <Modal
          title={`编辑记忆 ${editing.id}`}
          onClose={() => setEditing(null)}
          actions={
            <>
              <button type="button" className="btn" onClick={() => setEditing(null)}>
                取消
              </button>
              <button type="button" className="btn primary" onClick={() => void saveEdit()}>
                保存
              </button>
            </>
          }
        >
          <div className="field">
            <label className="lbl" htmlFor="memory-edit">
              记忆内容
            </label>
            <input
              id="memory-edit"
              className="text"
              type="text"
              value={editText}
              autoFocus
              onChange={(event) => setEditText(event.target.value)}
              onKeyDown={(event) => {
                if (event.key === "Enter" && !event.nativeEvent.isComposing) {
                  event.preventDefault();
                  void saveEdit();
                }
              }}
            />
            <span className="count">{`${chars(editText.trim())} / ${limits.entry}`}</span>
          </div>
          {editMsg === null ? null : <p className="finding err">{editMsg}</p>}
        </Modal>
      ) : null}

      {notice === null ? null : (
        <Modal title={notice.title} onClose={() => setNotice(null)} actions={dialogActions}>
          <p className="finding err">{notice.message}</p>
          {notice.hint === "" ? null : <p className="finding hint">提示：{notice.hint}</p>}
        </Modal>
      )}

      {confirmEl}
    </>
  );
}

/** 「pinned · 到 2026-01-01 · 本目录不注入」这一栏。 */
function memoryTags(row: MemoryRow): string {
  const tags: string[] = [];
  if (row.pinned) tags.push("pinned");
  if (row.until !== null) tags.push(`到 ${row.until}`);
  if (!row.injected) tags.push("本目录不注入");
  return tags.join(" · ");
}
