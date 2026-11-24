// 文档面板：档案（PROFILE.md）与交接共用的实时预览编辑区（PLAN §4.9）。
//
// 一个面板自己做完一件事：拉文档 → 编辑并标记未保存 → 保存（带 If-Match）→ 409 时给
// 「重新载入 / 查看差异 / 覆盖」三个选择。页面只提供 limit 与「保存后刷新了什么」的回调，
// 所以交接页和档案页用的是同一份代码，行为不会走偏。
//
// 数据自己拉（而不是从 App 的 useAsync 传下来）：保存与冲突都会拿到新的 version，
// 面板必须能立刻把它接上，中间再经一层 props 只会让「保存后还是旧版本」的 bug 有机可乘。

import { useCallback, useEffect, useRef, useState } from "react";
import type { EditorView } from "@codemirror/view";
import { HttpError, explain } from "../api/client";
import { api } from "../api/endpoints";
import type { Doc } from "../api/types";
import { createEditor, lineSeparatorOf } from "../editor/markdown";
import { Modal, useConfirm } from "../shell/Dialog";
import { useToast } from "../shell/Toast";
import { diffLines, foldContext, type DiffRow } from "./diff";
import { useDirty } from "./dirty";
import { registerDocSaver } from "./docSave";

export interface DocPaneProps {
  kind: "profile" | "handoff";
  staff: string;
  /** 字数上限（`meta.limits.*`）；没有 meta 时传 null，只显示字数。 */
  limit: number | null;
  /** 保存、重新载入、清空之后调用：页面拿它刷新详情里的字数与 lint。 */
  onChanged: () => void;
  /**
   * 这个面板现在是不是可见。档案与交接两个面板一直挂着（切标签只切 hidden），
   * 浏览器里同一时刻只能有一个 `#save-btn` / `#doc-count`，所以句柄只挂在可见的那个上。
   */
  active: boolean;
}

function chars(text: string): number {
  return Array.from(text).length;
}

const TEXT = {
  profile: {
    title: "PROFILE.md",
    aria: "PROFILE.md 编辑区",
    placeholder: "还没有 PROFILE.md，直接输入，保存后创建。",
    saved: "PROFILE.md 已保存",
  },
  handoff: {
    title: "交接",
    aria: "交接编辑区",
    placeholder: "当前项目还没有交接，直接输入，保存后新建。",
    saved: "交接已保存",
  },
} as const;

interface Failure {
  message: string;
  hint: string;
}

export function DocPane({ kind, staff, limit, active, onChanged }: DocPaneProps) {
  const toast = useToast();
  const [confirmEl, confirm] = useConfirm();
  const text = TEXT[kind];

  const [doc, setDoc] = useState<Doc | null>(null);
  const [buf, setBuf] = useState("");
  const [loadError, setLoadError] = useState<string | null>(null);
  const [msg, setMsg] = useState<Failure | null>(null);
  const [saving, setSaving] = useState(false);
  const [conflict, setConflict] = useState<Failure | null>(null);
  const [diff, setDiff] = useState<{ latest: string } | null>(null);
  const [generation, setGeneration] = useState(0);

  // 编辑器回调与保存流程互相引用：回调里通过 ref 读最新一份，避免重建编辑器。
  const savingRef = useRef(false);
  const docRef = useRef<Doc | null>(null);
  const bufRef = useRef("");
  const versionRef = useRef("");
  const viewRef = useRef<EditorView | null>(null);
  const hostRef = useRef<HTMLDivElement | null>(null);

  const dirty = doc !== null && buf !== doc.text;
  useDirty(`document:${kind}:${staff}`, text.title, dirty);

  const fetchLatest = useCallback(async (): Promise<{ doc: Doc; etag: string | null }> => {
    const reply =
      kind === "profile" ? await api.docs.profile(staff) : await api.docs.handoff(staff);
    return { doc: reply.data, etag: reply.etag };
  }, [kind, staff]);

  /** 把磁盘上的版本换进来；内容或换行符变了才重建编辑器（否则保留撤销栈）。 */
  const applyFresh = useCallback((next: Doc, etag: string | null) => {
    const previous = docRef.current;
    const view = viewRef.current;
    docRef.current = next;
    versionRef.current = etag ?? next.version;
    bufRef.current = next.text;
    setDoc(next);
    setBuf(next.text);
    const separatorChanged =
      previous !== null && lineSeparatorOf(previous.text) !== lineSeparatorOf(next.text);
    if (view === null || separatorChanged || view.state.sliceDoc() !== next.text) {
      setGeneration((value) => value + 1);
    }
  }, []);

  /** 重新读磁盘上的正文；返回是否成功，调用方据此决定要不要报「已载入」。 */
  const load = useCallback(async (): Promise<boolean> => {
    try {
      const latest = await fetchLatest();
      applyFresh(latest.doc, latest.etag);
      setLoadError(null);
      return true;
    } catch (err) {
      const info = explain(err);
      setLoadError(info.hint === "" ? info.message : `${info.message}（提示：${info.hint}）`);
      return false;
    }
  }, [fetchLatest, applyFresh]);

  useEffect(() => {
    void load();
  }, [load]);

  /** 保存成功后把本地基线与版本一起推进：编辑器内容没变，所以不重建（撤销栈留着）。 */
  const applySaved = useCallback((version: string, saved: string) => {
    const current = docRef.current;
    if (current === null) return;
    // 保存期间用户可能又敲了字：基线推进到服务端存下的版本，缓冲区用编辑器里的最新文本。
    // 这样 dirty 仍为真，下一次保存能把新输入带上，而不是把输入静默改成「已保存」。
    const live = viewRef.current?.state.doc.toString() ?? bufRef.current;
    const next: Doc = { ...current, text: saved, exists: true, version };
    docRef.current = next;
    versionRef.current = version;
    bufRef.current = live;
    setDoc(next);
    setBuf(live);
  }, []);

  const save = useCallback(async () => {
    const current = docRef.current;
    // 用 ref 挡重入：CodeMirror 的 Mod-s 先处理再冒泡到全局 Ctrl/⌘+S，
    // 同一次按键会走到这里两次，此时 React 的 saving 状态还没刷新。
    if (current === null || savingRef.current) return;
    const body = bufRef.current;
    if (body === current.text) {
      toast({ text: "没有需要保存的修改" });
      return;
    }
    savingRef.current = true;
    setSaving(true);
    setMsg(null);
    try {
      const ifMatch = versionRef.current === "" ? current.version : versionRef.current;
      if (kind === "profile") {
        const reply = await api.docs.saveProfile(staff, body, ifMatch);
        applySaved(reply.etag ?? reply.data.version, body);
      } else {
        const reply = await api.docs.saveHandoff(staff, body, ifMatch);
        applySaved(reply.etag ?? current.version, body);
      }
      toast({ text: text.saved });
      onChanged();
    } catch (err) {
      if (err instanceof HttpError && err.conflict) {
        setConflict({ message: err.message, hint: err.hint });
      } else {
        setMsg(explain(err));
      }
    } finally {
      savingRef.current = false;
      setSaving(false);
    }
  }, [applySaved, kind, onChanged, staff, text.saved, toast]);

  const saveRef = useRef(save);
  useEffect(() => {
    saveRef.current = save;
  }, [save]);

  // 全局 Ctrl/⌘+S 也能保存当前文档（旧网页就是全局的，焦点可以在员工列表或搜索框里）。
  useEffect(() => registerDocSaver(kind, () => void saveRef.current()), [kind]);

  // 编辑器只建一次；重建由 generation 触发（换员工、重新载入后内容/换行符变了）。
  useEffect(() => {
    const host = hostRef.current;
    const current = docRef.current;
    if (host === null || current === null) return;
    const view = createEditor(host, {
      doc: current.text,
      ariaLabel: text.aria,
      placeholder: text.placeholder,
      onChange: (value) => {
        bufRef.current = value;
        setBuf(value);
      },
      onSave: () => {
        void saveRef.current();
        return true;
      },
      notify: (message, error) => {
        toast(error === true ? { text: message, error: true } : { text: message });
      },
    });
    viewRef.current = view;
    return () => {
      viewRef.current = null;
      view.destroy();
    };
  }, [generation, text.aria, text.placeholder, toast]);

  const reload = async () => {
    setConflict(null);
    setDiff(null);
    // 载入失败时 load() 已经把错误画进面板，不能再报「已载入」。
    if (await load()) toast({ text: "已载入磁盘上的最新版本" });
  };

  const openDiff = async () => {
    try {
      const latest = await fetchLatest();
      setDiff({ latest: latest.doc.text });
      setConflict(null);
    } catch (err) {
      const info = explain(err);
      setMsg(info);
    }
  };

  /** 「用我的版本覆盖」：拿磁盘最新的 version 当 If-Match，再用本地正文写一次。 */
  const overwrite = async () => {
    try {
      const latest = await fetchLatest();
      if (latest.doc.text === bufRef.current) {
        // 磁盘上已经是这份内容，没有可覆盖的差异。
        setConflict(null);
        setDiff(null);
        applyFresh(latest.doc, latest.etag);
        return;
      }
      versionRef.current = latest.etag ?? latest.doc.version;
      setConflict(null);
      setDiff(null);
      await saveRef.current();
    } catch (err) {
      setMsg(explain(err));
    }
  };

  const clearHandoff = async () => {
    const current = docRef.current;
    if (current === null) return;
    const ok = await confirm({
      title: "清空交接",
      message: "当前交接会改名为 .prev.md（可以从那里找回），之后当前项目没有交接。继续吗？",
      okLabel: "清空",
      danger: true,
    });
    if (!ok) return;
    try {
      await api.docs.clearHandoff(staff, versionRef.current === "" ? current.version : versionRef.current);
      toast({ text: "交接已清空（旧内容在 .prev.md）" });
      await load();
      onChanged();
    } catch (err) {
      if (err instanceof HttpError && err.conflict) {
        setConflict({ message: err.message, hint: err.hint });
      } else {
        setMsg(explain(err));
      }
    }
  };

  if (loadError !== null) {
    return (
      <div className="doc-pane">
        <p className="finding err">{loadError}</p>
      </div>
    );
  }
  if (doc === null) {
    return (
      <div className="doc-pane">
        <p className="muted">加载中…</p>
      </div>
    );
  }

  const count = chars(buf);
  const over = limit !== null && count > limit;
  const hintNode = (failure: Failure) =>
    failure.hint === "" ? null : <p className="finding hint">提示：{failure.hint}</p>;

  return (
    <div className="doc-pane">
      <div className="doc-bar">
        <h2>{text.title}</h2>
        <span className="dot" data-dirty={kind} hidden={!dirty} title="未保存">
          {" ●"}
        </span>
        <span id={active ? "doc-count" : undefined} className={over ? "count faint over" : "count faint"}>
          {limit === null ? `${count} 字` : `${count} / ${limit} 字`}
        </span>
        {kind === "handoff" && doc.exists ? (
          <button type="button" className="link" onClick={() => void clearHandoff()}>
            清空…
          </button>
        ) : null}
        <button
          type="button"
          id={active ? "save-btn" : undefined}
          className="btn primary"
          disabled={!dirty || saving}
          onClick={() => void save()}
        >
          保存
        </button>
      </div>
      <div id={active ? "doc-msg" : undefined}>
        {msg !== null ? (
          <>
            <p className="finding err">{msg.message}</p>
            {hintNode(msg)}
          </>
        ) : null}
      </div>
      <div className="cm-host" ref={hostRef} data-kind={kind} />

      {conflict !== null ? (
        <Modal
          title="文件已被别处修改"
          onClose={() => setConflict(null)}
          actions={
            <>
              <button type="button" className="btn" onClick={() => setConflict(null)}>
                取消（继续编辑）
              </button>
              <button type="button" className="btn danger" onClick={() => void reload()}>
                重新载入
              </button>
              <button type="button" className="btn primary" onClick={() => void openDiff()}>
                查看差异…
              </button>
            </>
          }
        >
          <p>{`${text.title} 在你打开之后被别处（CLI 或 agent）改过，这次保存没有写入。`}</p>
          <p className="finding err">{conflict.message}</p>
          {hintNode(conflict)}
          <p className="muted">「重新载入」会丢掉你的修改；「查看差异」可以比较后决定是否覆盖。</p>
        </Modal>
      ) : null}

      {diff !== null ? (
        <Modal
          title="查看差异"
          wide
          onClose={() => setDiff(null)}
          actions={
            <>
              <button type="button" className="btn" onClick={() => setDiff(null)}>
                取消（继续编辑）
              </button>
              <button type="button" className="btn danger" onClick={() => void reload()}>
                放弃我的修改
              </button>
              <button type="button" className="btn primary" onClick={() => void overwrite()}>
                用我的版本覆盖
              </button>
            </>
          }
        >
          <DiffBody latest={diff.latest} mine={buf} />
        </Modal>
      ) : null}

      {confirmEl}
    </div>
  );
}

function diffClass(op: DiffRow[0]): string | undefined {
  if (op === "+") return "add";
  if (op === "-") return "del";
  if (op === "⋯") return "fold faint";
  return undefined;
}

function DiffBody({ latest, mine }: { latest: string; mine: string }) {
  const rows = foldContext(diffLines(latest, mine), 3);
  const changed = diffLines(latest, mine).filter((row) => row[0] !== " ").length;
  return (
    <>
      <p className="muted">{`− 磁盘上的最新版本　+ 你的修改　共 ${changed} 行不同`}</p>
      <div className="diff mono">
        {rows.map((row, index) => (
          <div
            // 差异行没有稳定 id，行号在这里就是它在这份差异里的位置。
            key={index}
            className={diffClass(row[0])}
          >
            <span className="op">{row[0] === " " ? " " : row[0]}</span>
            {row[1]}
          </div>
        ))}
      </div>
    </>
  );
}
