// 记忆标签：新增 / 修改 / 退役，以及「被别处改过」时的重新载入提示（PLAN §4.9、旧 web/app.js）。
//
// 记忆条目走 `/api/staff/<name>/memory`，与 `crew mem` 命令同一套读写；列表里的 `injected`
// 表示这条在当前项目会不会注入，标签一栏据此显示「本目录不注入」。
//
// 标题、相似条目的 409、按注入成本算的用量见 PLAN §4.19 MI4；计数与要发的字段在 `memoryForm.ts`。

import { useRef, useState, type ReactNode } from "react";
import { HttpError, type Deferred } from "../api/client";
import { api } from "../api/endpoints";
import type { MemoryRow, Meta, NewMemory, SimilarCandidate } from "../api/types";
import { useAsync } from "../hooks";
import { useT, type TFn } from "../i18n/I18nProvider";
import { Modal, useConfirm } from "../shell/Dialog";
import { useToast } from "../shell/Toast";
import { useDirty } from "../widgets/dirty";
import { FailureText } from "../widgets/Failure";
import {
  addProblem,
  DEFAULT_MEMORY_LIMITS,
  editPlan,
  memoryUsage,
  notSameAs,
  textCount,
  titleCount,
  type Count,
  type MemoryLimits,
} from "./memoryForm.ts";

export interface MemoryTabProps {
  /** 员工名（`detail.name`）。 */
  name: string;
  /** `meta.limits` 与 `meta.project.root` 的来源；没拉到 meta 时用默认上限。 */
  meta: Meta | null;
  /** 记忆增删改之后刷新详情（头部「记忆 N 条 / M 字」）。必填：之前漏传就是头部不刷新的 bug（review-tw）。 */
  onChanged: () => void;
}

interface Notice {
  title: string;
  /** 原始错误，渲染时按当前语言展开。 */
  failure: Deferred;
  /** 覆盖错误自带提示的 `Deferred`；null 表示用错误自己的 hint。 */
  hint: Deferred | null;
  /** true：按钮是「重新载入」；false：按钮是「知道了」。 */
  reload: boolean;
}

export function MemoryTab({ name, meta, onChanged }: MemoryTabProps) {
  const t = useT();
  const toast = useToast();
  const [confirmEl, confirm] = useConfirm();
  const memory = useAsync((signal) => api.memory.list(name, signal), `memory:${name}`);
  const [msg, setMsg] = useState<Deferred | null>(null);
  const [notice, setNotice] = useState<Notice | null>(null);
  const [editing, setEditing] = useState<Editing | null>(null);
  const [editTitle, setEditTitle] = useState("");
  const [editText, setEditText] = useState("");
  const [editMsg, setEditMsg] = useState<Deferred | null>(null);
  /** 上一次新增被判成相似时的候选；改了标题或正文就清掉，免得对着旧候选「仍然新增」。 */
  const [similar, setSimilar] = useState<SimilarCandidate[] | null>(null);
  const textRef = useRef<HTMLTextAreaElement>(null);

  const [title, setTitle] = useState("");
  const [text, setText] = useState("");
  const [onlyProject, setOnlyProject] = useState(false);
  const [until, setUntil] = useState("");
  const [source, setSource] = useState("");
  const [pinned, setPinned] = useState(false);

  const limits: MemoryLimits =
    meta === null
      ? DEFAULT_MEMORY_LIMITS
      : {
          title: meta.limits.memory_title_chars,
          entry: meta.limits.memory_entry_chars,
          untitled: meta.limits.memory_untitled_chars,
          inject: meta.limits.memory_inject_chars,
          entries: meta.limits.memory_entries,
        };
  const rows = memory.data ?? [];
  const usage = memoryUsage(rows, limits);
  // 新增一律带标题，正文按有标题的上限计。
  const addTitle = titleCount(title, limits.title);
  const addText = textCount(text, true, limits);

  // 编辑弹层里的改动也要能挡住切员工（档案编辑器在 DocPane 里自己登记）。
  useDirty(
    `memory:${name}:${editing === null ? "" : editing.id}`,
    editing === null ? t("memory") : t("memory {id}", { id: editing.id }),
    editing !== null && editPlan(editing.base, editTitle, editText).kind !== "unchanged",
  );

  const refresh = () => {
    memory.reload();
    onChanged();
  };

  const conflictNotice = (title: string, err: HttpError): Notice => ({
    title,
    failure: { err },
    // 冲突时补一句自己的下一步，覆盖服务端给的 hint。
    hint: { key: "Reload, then change it again." },
    reload: true,
  });

  const clearDraft = () => {
    setTitle("");
    setText("");
    setUntil("");
    setSource("");
    setPinned(false);
    setOnlyProject(false);
    setSimilar(null);
    setMsg(null);
  };

  /** `notSame` 为 null 是普通新增；「仍然新增」传入全部候选 id。 */
  const add = async (notSame: string[] | null = null) => {
    const problem = addProblem(title, text);
    if (problem !== null) {
      setMsg({ key: problem });
      return;
    }
    const body: NewMemory = { title: title.trim(), text: text.trim() };
    if (onlyProject && meta !== null) body.project = meta.project.root;
    if (until !== "") body.until = until;
    if (source.trim() !== "") body.source = source.trim();
    if (pinned) body.pinned = true;
    if (notSame !== null) body.not_same_as = notSame;
    try {
      const reply = await api.memory.add(name, body);
      toast({ text: t("Added memory {id}", { id: reply.data.id }) });
      clearDraft();
      refresh();
    } catch (err) {
      if (err instanceof HttpError && err.similar !== null) {
        setSimilar(err.similar);
        setMsg(null);
        return;
      }
      setSimilar(null);
      setMsg({ err });
    }
  };

  const startEdit = (row: MemoryRow, fromSimilar = false) => {
    setEditing({ id: row.id, base: { title: row.title, text: row.text }, fromSimilar });
    setEditTitle(row.title ?? "");
    setEditText(row.text);
    setEditMsg(null);
  };

  const saveEdit = async () => {
    if (editing === null) return;
    const plan = editPlan(editing.base, editTitle, editText);
    if (plan.kind === "problem") {
      setEditMsg({ key: plan.msg });
      return;
    }
    if (plan.kind === "unchanged") {
      setEditing(null);
      return;
    }
    try {
      await api.memory.update(name, editing.id, plan.patch, editing.base.text);
      toast({ text: t("Updated memory {id}", { id: editing.id }) });
      setEditing(null);
      // 从相似候选点进来改的：草稿已经并进那一条，不再留着等人「仍然新增」。
      if (editing.fromSimilar) clearDraft();
      else setMsg(null);
      refresh();
    } catch (err) {
      if (err instanceof HttpError && err.conflict) {
        setEditing(null);
        setNotice(conflictNotice(t("Memory changed elsewhere"), err));
        return;
      }
      setEditMsg({ err });
    }
  };

  const retire = async (row: MemoryRow) => {
    const ok = await confirm({
      title: t("Retire memory {id}", { id: row.id }),
      message: t("\"{text}\" is removed from memory; the log keeps the original text, and you can undo it under \"Log\".", { text: row.text }),
      okLabel: t("Retire"),
      danger: true,
    });
    if (!ok) return;
    try {
      await api.memory.retire(name, row.id, row.text);
      toast({ text: t("Retired memory {id}", { id: row.id }) });
      setMsg(null);
      refresh();
    } catch (err) {
      if (err instanceof HttpError && err.conflict) {
        setNotice(conflictNotice(t("Memory changed elsewhere"), err));
        return;
      }
      setNotice({
        title: t("Retire failed"),
        failure: { err },
        hint: null,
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
      {notice?.reload === true ? t("Reload") : t("Got it")}
    </button>
  );

  const updateCandidate = (id: string) => {
    const row = rows.find((r) => r.id === id);
    if (row === undefined) {
      // 候选是服务端刚查出来的，列表可能还是旧的：先刷新，让人再点一次。
      memory.reload();
      setMsg({ key: "Memory {id} is not in the list yet; the list was reloaded, try again.", params: { id } });
      return;
    }
    startEdit(row, true);
  };

  const editTitled = editing !== null && (editing.base.title !== null || editTitle.trim() !== "");

  return (
    <>
      <div className="mem-add">
        <div className="line">
          <input
            className="text"
            type="text"
            value={title}
            placeholder={t("Title: one line saying when it applies and what to do")}
            aria-label={t("Memory title")}
            onChange={(event) => {
              setTitle(event.target.value);
              setSimilar(null);
            }}
            onKeyDown={(event) => {
              if (event.key === "Enter" && !event.nativeEvent.isComposing) {
                event.preventDefault();
                textRef.current?.focus();
              }
            }}
          />
          <CountBadge count={addTitle} overTip={t("Over the {n}-character title limit; saving will be refused", { n: addTitle.max })} />
        </div>
        <div className="line">
          <textarea
            ref={textRef}
            className="text"
            rows={3}
            value={text}
            placeholder={t("Details and why (Ctrl+Enter to add)")}
            aria-label={t("New memory")}
            onChange={(event) => {
              setText(event.target.value);
              setSimilar(null);
            }}
            onKeyDown={(event) => {
              if (event.key === "Enter" && (event.ctrlKey || event.metaKey) && !event.nativeEvent.isComposing) {
                event.preventDefault();
                void add();
              }
            }}
          />
          <CountBadge count={addText} overTip={t("Over the {n}-character text limit; saving will be refused", { n: addText.max })} />
          <button type="button" className="btn primary" onClick={() => void add()}>
            {t("Add")}
          </button>
        </div>
        <div className="line opts">
          <label>
            <input
              type="checkbox"
              checked={onlyProject}
              onChange={(event) => setOnlyProject(event.target.checked)}
            />{" "}
            {t("Inject in this project only")}
          </label>
          <label>
            {t("Expires")}{" "}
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
            placeholder={t("Source (optional)")}
            aria-label={t("Source")}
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
        <div
          className={usage.full ? "faint over" : "faint"}
          title={t("Injection cost: a titled, unpinned entry counts its title; other entries count their text.")}
        >
          {t("{n} / {maxEntries} entries", { n: usage.entries, maxEntries: limits.entries })}
          {usage.full
            ? t(", injection cost {n} / {maxChars} characters: at the limit, retire old entries before adding", { n: usage.cost, maxChars: limits.inject })
            : t(", injection cost {n} / {maxChars} characters", { n: usage.cost, maxChars: limits.inject })}
        </div>
        {similar === null ? null : (
          <div className="finding" role="alert">
            <p>{t("This looks like memory you already have, so nothing was added. Update one of these, or add it anyway if it really is a different thing.")}</p>
            <table>
              <thead>
                <tr>
                  <th>id</th>
                  <th>{t("Memory title")}</th>
                  <th>{t("Similarity")}</th>
                  <th />
                </tr>
              </thead>
              <tbody>
                {similar.map((c) => (
                  <tr key={c.id}>
                    <td className="mono faint">{c.id}</td>
                    <td>{c.title ?? <span className="faint">{rows.find((r) => r.id === c.id)?.text ?? t("(untitled)")}</span>}</td>
                    <td className="mono">{c.score.toFixed(2)}</td>
                    <td className="tags">
                      <button type="button" className="link" onClick={() => updateCandidate(c.id)}>
                        {t("Update this one")}
                      </button>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
            <div className="line">
              <button type="button" className="btn" onClick={() => void add(notSameAs(similar))}>
                {t("Add anyway")}
              </button>
            </div>
          </div>
        )}
        <div id="mem-msg">
          {msg === null ? null : <FailureText failure={msg} />}
          {memory.error === null ? null : <FailureText failure={memory.error} />}
        </div>
      </div>

      {memory.loading && rows.length === 0 ? (
        <p className="muted">{t("Loading…")}</p>
      ) : rows.length === 0 ? (
        <p className="muted">{t("No memory entries.")}</p>
      ) : (
        <table>
          <thead>
            <tr>
              <th>id</th>
              <th>{t("Memory title")}</th>
              <th>{t("Text")}</th>
              <th />
              <th />
            </tr>
          </thead>
          <tbody>
            {rows.map((row) => (
              <tr key={row.id}>
                <td className="mono faint">{row.id}</td>
                <td>{row.title ?? <span className="faint">{t("(untitled)")}</span>}</td>
                <td>
                  {row.text}
                  {row.source === "" ? null : <div className="faint">{row.source}</div>}
                  {row.project === null ? null : (
                    <div className="mono faint">{t("project {project}", { project: row.project })}</div>
                  )}
                </td>
                <td className="faint tags">{memoryTags(row, t)}</td>
                <td className="tags">
                  <button type="button" className="link" onClick={() => startEdit(row)}>
                    {t("Edit")}
                  </button>{" "}
                  <button type="button" className="link danger" onClick={() => void retire(row)}>
                    {t("Retire")}
                  </button>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      )}

      {editing !== null ? (
        <Modal
          title={t("Edit memory {id}", { id: editing.id })}
          onClose={() => setEditing(null)}
          actions={
            <>
              <button type="button" className="btn" onClick={() => setEditing(null)}>
                {t("Cancel")}
              </button>
              <button type="button" className="btn primary" onClick={() => void saveEdit()}>
                {t("Save")}
              </button>
            </>
          }
        >
          <div className="form">
            {editing.fromSimilar ? (
              <div className="field">
                <span className="lbl">{t("Your new draft: merge what this entry is missing")}</span>
                <div className="faint">
                  <div>{title.trim()}</div>
                  <div>{text.trim()}</div>
                </div>
              </div>
            ) : null}
            <div className="field">
              <label className="lbl" htmlFor="memory-edit-title">
                {t("Memory title")}
              </label>
              <div className="line">
                <input
                  id="memory-edit-title"
                  className="text"
                  type="text"
                  value={editTitle}
                  autoFocus
                  placeholder={editing.base.title === null ? t("No title yet; leave empty to keep it that way") : undefined}
                  onChange={(event) => setEditTitle(event.target.value)}
                  onKeyDown={(event) => {
                    if (event.key === "Enter" && !event.nativeEvent.isComposing) {
                      event.preventDefault();
                      void saveEdit();
                    }
                  }}
                />
                <CountBadge
                  count={titleCount(editTitle, limits.title)}
                  overTip={t("Over the {n}-character title limit; saving will be refused", { n: limits.title })}
                />
              </div>
            </div>
            <div className="field">
              <label className="lbl" htmlFor="memory-edit">
                {t("Memory text")}
              </label>
              <div className="line">
                <textarea
                  id="memory-edit"
                  className="text"
                  rows={6}
                  value={editText}
                  onChange={(event) => setEditText(event.target.value)}
                  onKeyDown={(event) => {
                    if (event.key === "Enter" && (event.ctrlKey || event.metaKey) && !event.nativeEvent.isComposing) {
                      event.preventDefault();
                      void saveEdit();
                    }
                  }}
                />
                <CountBadge
                  count={textCount(editText, editTitled, limits)}
                  overTip={t("Over the {n}-character text limit; saving will be refused", { n: textCount(editText, editTitled, limits).max })}
                />
              </div>
            </div>
          </div>
          {editMsg === null ? null : <FailureText failure={editMsg} />}
        </Modal>
      ) : null}

      {notice === null ? null : (
        <Modal title={notice.title} onClose={() => setNotice(null)} actions={dialogActions}>
          <FailureText failure={notice.failure} hint={notice.hint} />
        </Modal>
      )}

      {confirmEl}
    </>
  );
}

interface Editing {
  id: string;
  /** 打开弹层时读到的标题和正文：判断改了什么、`base` 版本校验都用它。 */
  base: { title: string | null; text: string };
  /** 从相似候选的「更新这条」点进来的：保存后清掉新增草稿。 */
  fromSimilar: boolean;
}

function CountBadge({ count, overTip }: { count: Count; overTip: string }) {
  return (
    <span className={count.over ? "count over" : "count"} title={count.over ? overTip : undefined}>
      {`${count.n} / ${count.max}`}
    </span>
  );
}

/** 「pinned · 到 2026-01-01 · 本目录不注入」这一栏。 */
function memoryTags(row: MemoryRow, t: TFn): string {
  const tags: string[] = [];
  if (row.pinned) tags.push("pinned");
  if (row.until !== null) tags.push(t("until {until}", { until: row.until }));
  if (!row.injected) tags.push(t("not injected in this directory"));
  return tags.join(" · ");
}
