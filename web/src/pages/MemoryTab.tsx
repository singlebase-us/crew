// 记忆标签：新增 / 修改 / 退役，以及「被别处改过」时的重新载入提示（PLAN §4.9、旧 web/app.js）。
//
// 记忆条目走 `/api/staff/<name>/memory`，与 `crew mem` 命令同一套读写；列表里的 `injected`
// 表示这条在当前项目会不会注入，标签一栏据此显示「本目录不注入」。

import { useState, type ReactNode } from "react";
import { HttpError, describe, explain, type Deferred } from "../api/client";
import type { Lang } from "../i18n/core";
import { api } from "../api/endpoints";
import type { MemoryRow, Meta, NewMemory } from "../api/types";
import { useAsync } from "../hooks";
import { useLang, useT, type TFn } from "../i18n/I18nProvider";
import { Modal, useConfirm } from "../shell/Dialog";
import { useToast } from "../shell/Toast";
import { useDirty } from "../widgets/dirty";
import { FailureText } from "../widgets/Failure";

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
  /** hint 那段文字的语言（`hint === ""` 时不渲染，值无意义）。 */
  hintLang: Lang;
  /** true：按钮是「重新载入」；false：按钮是「知道了」。 */
  reload: boolean;
}

export function MemoryTab({ name, meta, onChanged }: MemoryTabProps) {
  const t = useT();
  const lang = useLang();
  const toast = useToast();
  const [confirmEl, confirm] = useConfirm();
  const memory = useAsync((signal) => api.memory.list(name, signal), `memory:${name}`);
  const [msg, setMsg] = useState<Deferred | null>(null);
  const [notice, setNotice] = useState<Notice | null>(null);
  const [editing, setEditing] = useState<{ id: string; base: string } | null>(null);
  const [editText, setEditText] = useState("");
  const [editMsg, setEditMsg] = useState<Deferred | null>(null);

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
    editing === null ? t("memory.dirty_label") : t("memory.dirty_label_id", { id: editing.id }),
    editing !== null && editText !== editing.base,
  );

  const refresh = () => {
    memory.reload();
    onChanged?.();
  };

  /** 弹层内部要马上定稿的文案（notice）；页面上的提示走 `Deferred`，渲染时才展开。 */
  const oneLine = (err: unknown): string => describe({ err }, t, lang);

  const conflictNotice = (title: string, err: HttpError): Notice => ({
    title,
    message: explain(err, t, lang).message,
    hint: t("memory.conflict_hint"),
    // 「重新载入后再改」是界面自己的话，跟着界面语言走。
    hintLang: lang,
    reload: true,
  });

  const add = async () => {
    const trimmed = text.trim();
    if (trimmed === "") {
      setMsg({ key: "memory.add_empty" });
      return;
    }
    const body: NewMemory = { text: trimmed };
    if (onlyProject && meta !== null) body.project = meta.project.root;
    if (until !== "") body.until = until;
    if (source.trim() !== "") body.source = source.trim();
    if (pinned) body.pinned = true;
    try {
      const reply = await api.memory.add(name, body);
      toast({ text: t("memory.add_done", { id: reply.data.id }) });
      setText("");
      setUntil("");
      setSource("");
      setPinned(false);
      setOnlyProject(false);
      setMsg(null);
      refresh();
    } catch (err) {
      setMsg({ err });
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
      setEditMsg({ key: "memory.edit_empty" });
      return;
    }
    try {
      await api.memory.update(name, editing.id, trimmed, editing.base);
      toast({ text: t("memory.edit_done", { id: editing.id }) });
      setEditing(null);
      setMsg(null);
      refresh();
    } catch (err) {
      if (err instanceof HttpError && err.conflict) {
        setEditing(null);
        setNotice(conflictNotice(t("memory.conflict_title"), err));
        return;
      }
      setEditMsg({ err });
    }
  };

  const retire = async (row: MemoryRow) => {
    const ok = await confirm({
      title: t("memory.retire_confirm_title", { id: row.id }),
      message: t("memory.retire_confirm_message", { text: row.text }),
      okLabel: t("memory.retire_btn"),
      danger: true,
    });
    if (!ok) return;
    try {
      await api.memory.retire(name, row.id, row.text);
      toast({ text: t("memory.retire_done", { id: row.id }) });
      setMsg(null);
      refresh();
    } catch (err) {
      if (err instanceof HttpError && err.conflict) {
        setNotice(conflictNotice(t("memory.conflict_title"), err));
        return;
      }
      setNotice({
        title: t("memory.retire_failed_title"),
        message: oneLine(err),
        hint: "",
        hintLang: lang,
        reload: false,
      });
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
      {notice?.reload === true ? t("common.reload_btn") : t("common.got_it_btn")}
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
            placeholder={t("memory.add_placeholder")}
            aria-label={t("memory.add_aria")}
            onChange={(event) => setText(event.target.value)}
            onKeyDown={(event) => {
              if (event.key === "Enter" && !event.nativeEvent.isComposing) {
                event.preventDefault();
                void add();
              }
            }}
          />
          <span
            className={addOver ? "count over" : "count"}
            title={
              addOver ? t("memory.over_entry_limit", { n: limits.entry }) : undefined
            }
          >
            {`${chars(text.trim())} / ${limits.entry}`}
          </span>
          <button type="button" className="btn primary" onClick={() => void add()}>
            {t("memory.add_btn")}
          </button>
        </div>
        <div className="line opts">
          <label>
            <input
              type="checkbox"
              checked={onlyProject}
              onChange={(event) => setOnlyProject(event.target.checked)}
            />{" "}
            {t("memory.only_project_label")}
          </label>
          <label>
            {t("memory.until_label")}{" "}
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
            placeholder={t("memory.source_placeholder")}
            aria-label={t("memory.source_aria")}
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
          {t("memory.usage_entries", { n: rows.length, maxEntries: limits.entries })}
          {full
            ? t("memory.usage_chars_full", { n: used, maxChars: limits.total })
            : t("memory.usage_chars", { n: used, maxChars: limits.total })}
        </div>
        <div id="mem-msg">
          {msg === null ? null : <FailureText failure={msg} />}
          {memory.error === null ? null : <p className="finding err">{memory.error}</p>}
        </div>
      </div>

      {memory.loading && rows.length === 0 ? (
        <p className="muted">{t("common.loading")}</p>
      ) : rows.length === 0 ? (
        <p className="muted">{t("memory.empty")}</p>
      ) : (
        <table>
          <thead>
            <tr>
              <th>id</th>
              <th>{t("memory.col_text_label")}</th>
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
                    <div className="mono faint">{t("memory.project_tag", { project: row.project })}</div>
                  )}
                </td>
                <td className="faint tags">{memoryTags(row, t)}</td>
                <td className="tags">
                  <button type="button" className="link" onClick={() => startEdit(row)}>
                    {t("memory.edit_btn")}
                  </button>{" "}
                  <button type="button" className="link danger" onClick={() => void retire(row)}>
                    {t("memory.retire_btn")}
                  </button>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      )}

      {editing !== null ? (
        <Modal
          title={t("memory.edit_title", { id: editing.id })}
          onClose={() => setEditing(null)}
          actions={
            <>
              <button type="button" className="btn" onClick={() => setEditing(null)}>
                {t("common.cancel_btn")}
              </button>
              <button type="button" className="btn primary" onClick={() => void saveEdit()}>
                {t("common.save_btn")}
              </button>
            </>
          }
        >
          <div className="field">
            <label className="lbl" htmlFor="memory-edit">
              {t("memory.edit_label")}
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
          {editMsg === null ? null : <FailureText failure={editMsg} />}
        </Modal>
      ) : null}

      {notice === null ? null : (
        <Modal title={notice.title} onClose={() => setNotice(null)} actions={dialogActions}>
          <p className="finding err">{notice.message}</p>
          {notice.hint === "" ? null : (
            <p className="finding hint">
              {t("common.hint_label")}
              <span lang={notice.hintLang}>{notice.hint}</span>
            </p>
          )}
        </Modal>
      )}

      {confirmEl}
    </>
  );
}

/** 「pinned · 到 2026-01-01 · 本目录不注入」这一栏。 */
function memoryTags(row: MemoryRow, t: TFn): string {
  const tags: string[] = [];
  if (row.pinned) tags.push("pinned");
  if (row.until !== null) tags.push(t("memory.tag_until", { until: row.until }));
  if (!row.injected) tags.push(t("memory.tag_not_injected"));
  return tags.join(" · ");
}
