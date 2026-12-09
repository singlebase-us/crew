// 文档面板：档案（PROFILE.md）的实时预览编辑区（PLAN §4.9）。
//
// 一个面板自己做完一件事：拉文档 → 编辑并标记未保存 → 保存（带 If-Match）→ 409 时给
// 「重新载入 / 查看差异 / 覆盖」三个选择。页面只提供 limit 与「保存后刷新了什么」的回调。
//
// 数据自己拉（而不是从 App 的 useAsync 传下来）：保存与冲突都会拿到新的 version，
// 面板必须能立刻把它接上，中间再经一层 props 只会让「保存后还是旧版本」的 bug 有机可乘。

import { useCallback, useEffect, useRef, useState } from "react";
import type { EditorView } from "@codemirror/view";
import { HttpError, explain, type Deferred, type Explained } from "../api/client";
import { api } from "../api/endpoints";
import type { Doc } from "../api/types";
import { createEditor, lineSeparatorOf } from "../editor/markdown";
import { useLang, useT } from "../i18n/I18nProvider";
import { Modal } from "../shell/Dialog";
import { useToast } from "../shell/Toast";
import { diffLines, foldContext, type DiffRow } from "./diff";
import { driftLines } from "./driftNotice";
import { useDirty } from "./useDirty";
import { FailureText } from "./Failure";
import { registerDocSaver } from "./docSave";
import { Hint } from "./Tooltip.tsx";

export interface DocPaneProps {
  kind: "profile";
  staff: string;
  /** 字数上限（`meta.limits.*`）；没有 meta 时传 null，只显示字数。 */
  limit: number | null;
  /** 保存、重新载入之后调用：页面拿它刷新详情里的字数与 lint。 */
  onChanged: () => void;
  /**
   * 这个面板现在是不是可见。面板一直挂着（切标签只切 hidden，不丢未保存的编辑），
   * `#save-btn` / `#doc-count` 这些句柄只在可见时挂上。
   */
  active: boolean;
  /** 第一次有东西可显示（文档载入了，或载入失败有了错误）时调一次：员工页据此决定什么时候换上来。 */
  onReady?: (() => void) | undefined;
}

function chars(text: string): number {
  return Array.from(text).length;
}

/**
 * 每个面板的文案。标题不在这里：`PROFILE.md` 是文件名，不翻译。
 */
const TEXT = {
  profile: {
    ariaKey: "PROFILE.md editor",
    placeholderKey: "No PROFILE.md yet. Type here; saving creates it.",
    savedKey: "PROFILE.md saved",
  },
} as const;

/** 「出了什么问题 + 下一步」，`hintLang` 决定 hint 那段文字标哪种语言。 */
type Failure = Explained;

export function DocPane({ kind, staff, limit, active, onChanged, onReady }: DocPaneProps) {
  const t = useT();
  const lang = useLang();
  const toast = useToast();
  const text = TEXT[kind];
  const title = "PROFILE.md";

  const [doc, setDoc] = useState<Doc | null>(null);
  const [buf, setBuf] = useState("");
  const [loadError, setLoadError] = useState<Deferred | null>(null);
  const [msg, setMsg] = useState<Deferred | null>(null);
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
  // 编辑器只建一次，placeholder / aria-label 在建立时取用。语言切换不重建编辑器：
  // 重建会丢掉撤销栈，还会让编辑器显示 docRef 里的旧正文而 buffer 里是用户改过的文本。
  const labelsRef = useRef<{ aria: string; placeholder: string }>({ aria: "", placeholder: "" });
  labelsRef.current = {
    aria: t(text.ariaKey),
    placeholder: t(text.placeholderKey),
  };
  // 载入只跟文档本身（kind / staff）走，不跟界面语言走：`t` 进 `load` 的依赖会让切语言时
  // 重新拉取磁盘正文，覆盖缓冲区并重建编辑器（未保存的编辑与撤销栈一起丢掉）。

  const settled = doc !== null || loadError !== null;
  const onReadyRef = useRef(onReady);
  onReadyRef.current = onReady;
  useEffect(() => {
    if (settled) onReadyRef.current?.();
  }, [settled]);

  const dirty = doc !== null && buf !== doc.text;
  useDirty(`document:${kind}:${staff}`, title, dirty, staff);

  const fetchLatest = useCallback(async (): Promise<{ doc: Doc; etag: string | null }> => {
    const reply = await api.docs.profile(staff);
    return { doc: reply.data, etag: reply.etag };
  }, [staff]);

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
      setLoadError({ err });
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
      toast({ text: t("Nothing to save") });
      return;
    }
    savingRef.current = true;
    setSaving(true);
    setMsg(null);
    try {
      const ifMatch = versionRef.current === "" ? current.version : versionRef.current;
      const reply = await api.docs.saveProfile(staff, body, ifMatch);
      applySaved(reply.etag ?? reply.data.version, body);
      const lines = driftLines(reply.data.warnings);
      // 有重复字段时用这条提示顶掉「已保存」：两边都说，用户只来得及看一条。
      toast({
        text:
          lines === null
            ? t(text.savedKey)
            : t("PROFILE.md repeats profile.toml on lines {lines}; keep those fields in profile.toml only", {
                lines,
              }),
      });
      onChanged();
    } catch (err) {
      if (err instanceof HttpError && err.conflict) {
        setConflict(explain(err, t, lang));
      } else {
        setMsg({ err });
      }
    } finally {
      savingRef.current = false;
      setSaving(false);
    }
  }, [applySaved, lang, onChanged, staff, t, text.savedKey, toast]);

  const saveRef = useRef(save);
  useEffect(() => {
    saveRef.current = save;
  }, [save]);

  // 全局 Ctrl/⌘+S 也能保存当前文档（旧网页就是全局的，焦点可以在员工列表或搜索框里）。只在面板可见时登记：
  // 员工页常驻、每个员工一个，看不见的那些不能接 Ctrl+S。
  useEffect(() => (active ? registerDocSaver(kind, staff, () => void saveRef.current()) : undefined), [kind, staff, active]);

  // 编辑器只建一次；重建由 generation 触发（换员工、重新载入后内容/换行符变了）。
  useEffect(() => {
    const host = hostRef.current;
    const current = docRef.current;
    if (host === null || current === null) return;
    const view = createEditor(host, {
      doc: current.text,
      ariaLabel: labelsRef.current.aria,
      placeholder: labelsRef.current.placeholder,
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
  }, [generation, toast]);

  const reload = async () => {
    setConflict(null);
    setDiff(null);
    // 载入失败时 load() 已经把错误画进面板，不能再报「已载入」。
    if (await load()) toast({ text: t("Loaded the latest version on disk") });
  };

  const openDiff = async () => {
    try {
      const latest = await fetchLatest();
      setDiff({ latest: latest.doc.text });
      setConflict(null);
    } catch (err) {
      setMsg({ err });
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
      setMsg({ err });
    }
  };

  if (loadError !== null) {
    return (
      <div className="doc-pane">
        <FailureText failure={loadError} />
      </div>
    );
  }
  if (doc === null) {
    return (
      <div className="doc-pane">
        <p className="muted">{t("Loading…")}</p>
      </div>
    );
  }

  const count = chars(buf);
  const over = limit !== null && count > limit;
  const hintNode = (failure: Failure) =>
    failure.hint === "" ? null : (
      <p className="finding hint">
        {t("Hint: ")}
        <span lang={failure.hintLang}>{failure.hint}</span>
      </p>
    );

  return (
    <div className="doc-pane">
      <div className="doc-bar">
        <h2>{title}</h2>
        <Hint label={t("Unsaved")}>
          <span className="dot" data-dirty={kind} hidden={!dirty} role="img" aria-label={t("Unsaved")}>
            {" ●"}
          </span>
        </Hint>
        <span id={active ? "doc-count" : undefined} className={over ? "count faint over" : "count faint"}>
          {limit === null
            ? t(["{n} character", "{n} characters"], { n: count })
            : t("{n} / {limit} characters", { n: count, limit })}
        </span>
        <button
          type="button"
          id={active ? "save-btn" : undefined}
          className="btn primary"
          disabled={!dirty || saving}
          onClick={() => void save()}
        >
          {t("Save")}
        </button>
      </div>
      <div id={active ? "doc-msg" : undefined}>
        {msg === null ? null : <FailureText failure={msg} />}
      </div>
      <div className="cm-host" ref={hostRef} data-kind={kind} />

      {conflict !== null ? (
        <Modal
          title={t("Changed elsewhere")}
          onClose={() => setConflict(null)}
          actions={
            <>
              <button type="button" className="btn" onClick={() => setConflict(null)}>
                {t("Cancel (keep editing)")}
              </button>
              <button type="button" className="btn danger" onClick={() => void reload()}>
                {t("Reload")}
              </button>
              <button type="button" className="btn primary" onClick={() => void openDiff()}>
                {t("View diff…")}
              </button>
            </>
          }
        >
          <p>{t("{title} changed elsewhere (CLI or agent) after you opened it, so this save was not written.", { title })}</p>
          <p className="finding err">{conflict.message}</p>
          {hintNode(conflict)}
          <p className="muted">{t("\"Reload\" discards your changes; use \"View diff\" to compare before deciding whether to overwrite.")}</p>
        </Modal>
      ) : null}

      {diff !== null ? (
        <Modal
          title={t("View diff")}
          wide
          onClose={() => setDiff(null)}
          actions={
            <>
              <button type="button" className="btn" onClick={() => setDiff(null)}>
                {t("Cancel (keep editing)")}
              </button>
              <button type="button" className="btn danger" onClick={() => void reload()}>
                {t("Discard my changes")}
              </button>
              <button type="button" className="btn primary" onClick={() => void overwrite()}>
                {t("Overwrite with my version")}
              </button>
            </>
          }
        >
          <DiffBody latest={diff.latest} mine={buf} />
        </Modal>
      ) : null}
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
  const t = useT();
  const rows = foldContext(diffLines(latest, mine), 3, t);
  const changed = diffLines(latest, mine).filter((row) => row[0] !== " ").length;
  return (
    <>
      <p className="muted">{t(["− latest version on disk, + your changes, {n} different line", "− latest version on disk, + your changes, {n} different lines"], { n: changed })}</p>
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
