// 整页「Changes」（ADR 0011 §3.1 第 4 条、§3.9）：一个实例 worktree 的改动，只读。
//
// 用户 2026-12-09：不要「未提交 / 提交」两个标签，照 Zed 的多文件 diff 把文件一个接一个排下来，每个可折叠，
// 顶部「全部展开 / 全部收起」。所以整页只有一条长卷：
// - 默认看未提交的改动（未暂存一组、已暂存一组）；
// - 从右侧栏「历史」（本分支的 `git log`）点一个提交，这一页换成那个提交改了的文件（相对它的父提交；顶部写明是
//   哪个提交）。回到未提交的改动：侧栏「改动」里点一个文件，或再打开一次这一页（徽标、右键「改动」、侧栏的整页按钮）。不和任何别的分支比较（用户 2026-12-09）。
// 从侧栏 / 徽标打开时内容里带 `pick`：切到那个提交、滚到那个文件并展开它。
//
// 没有暂存 / 提交 / 丢弃按钮（ADR 0011 §3.2），也没有「打开终端」（用户 2026-12-09 去掉）。

import { ChevronsDownUp, ChevronsUpDown, GitBranch, GitCommitHorizontal, RefreshCw } from "lucide-react";
import { type ReactNode, useEffect, useMemo, useRef, useState } from "react";
import { HttpError } from "../api/client";
import type { ChangeFile, FileDiff, ImageBlob } from "../api/types";
import { Ago, GroupHead, Totals } from "../changes/ChangeLists";
import { FileDiffSection } from "../changes/DiffView";
import { type ChangesPick, agoOf, dataOf, fileGroups, fileKey, isExpanded, type Load, lineTotals, listedPaths, setAll } from "../changes/model";
import { diffBytes, imageBytes, VersionedCache } from "../changes/diffCache";
import { DiffCacheContext, type DiffCaches, useChangesDetail, useCommitFiles } from "../changes/useChanges";
import { useT } from "../i18n/I18nProvider";
import { Hint } from "../widgets/Tooltip";
import { FailureInline } from "../widgets/Failure";

/** 页面缓存的上限（`diffCache.ts`，按最久没用的先丢）：diff 单个最多约 400 KB，图片一侧最多 5 MiB。 */
const DIFF_CACHE_BYTES = 16 * 1024 * 1024;
const IMAGE_CACHE_BYTES = 48 * 1024 * 1024;

export interface ChangesPageProps {
  address: string;
  /** 给人看的实例名（同标签页）。 */
  name: string;
  /** 打开时要定位的文件 / 提交；`null` = 默认（未提交的改动，从头看）。 */
  pick: ChangesPick | null;
  /**
   * 这一次「打开」的标识（工作区内容对象本身：每次打开都是新对象）。`pick` 为 `null` 时前后两次都是 `null`，只看
   * `pick` 认不出「又打开了一次」——而再打开一次（徽标、右键「改动」、侧栏的整页按钮）就是回到未提交的改动。
   */
  opened: object;
}

export function ChangesPage({ address, name, pick, opened }: ChangesPageProps) {
  const t = useT();
  const detail = useChangesDetail(address);
  const d = dataOf(detail.load);
  const [commit, setCommit] = useState<string | null>(pick?.kind === "commit" ? pick.sha : null);
  /** 用户点过的展开 / 收起（文件键 → 展开）；没点过的按默认（大 diff 收起）。换提交时清空。 */
  const [overrides, setOverrides] = useState<ReadonlyMap<string, boolean>>(new Map());
  /** 要滚到并展开的文件（侧栏点过来的）；滚到了就清掉。 */
  const [target, setTarget] = useState<string | null>(targetOf(pick));
  const scroller = useRef<HTMLDivElement>(null);
  /** 定位之后短暂盯住目标的 ResizeObserver（见下面定位那个 effect）。 */
  const pin = useRef<ResizeObserver | null>(null);
  useEffect(() => () => pin.current?.disconnect(), []);
  /** 这一页取回的 diff / 图片（`diffCache.ts`）：标签页开着就留着，关掉或换 agent（按地址重挂）时释放。 */
  const [stores] = useState(() => ({
    diffs: new VersionedCache<FileDiff>(DIFF_CACHE_BYTES, diffBytes),
    images: new VersionedCache<ImageBlob>(IMAGE_CACHE_BYTES, imageBytes),
  }));
  /** 「刷新」按的次数：展开着的未提交文件跟着重取（缓存里的那份先留在屏幕上）。 */
  const [generation, setGeneration] = useState(0);
  const caches = useMemo<DiffCaches>(() => ({ ...stores, generation }), [stores, generation]);
  const refresh = () => {
    detail.refresh();
    setGeneration((n) => n + 1);
  };

  const show = (sha: string | null) => {
    setCommit(sha);
    setOverrides(new Map());
    scroller.current?.scrollTo({ top: 0 });
  };

  // 同一页已开着又被打开一次（侧栏点文件 / 提交、徽标、右键「改动」、侧栏的整页按钮）：切过去并定位。没有 `pick`
  // 就回到未提交的改动——页面上不再有「回到未提交的改动」按钮（用户 2026-12-09 去掉），回去靠这些入口。
  const firstOpen = useRef(opened);
  useEffect(() => {
    if (firstOpen.current === opened) return;
    firstOpen.current = opened;
    const sha = pick?.kind === "commit" ? pick.sha : null;
    if (sha !== commit) show(sha);
    setTarget(targetOf(pick));
  }, [opened]);

  const commitFiles = useCommitFiles(address, commit);
  const shown = commit === null ? null : dataOf(commitFiles.load);
  const files: readonly ChangeFile[] = commit === null ? (d?.file_list ?? []) : (shown?.files ?? []);

  // 定位：先展开，下一次渲染再滚过去（区块展开后高度才对）。
  useEffect(() => {
    if (target === null) return;
    const file = files.find((entry) => fileKey(entry) === target);
    if (file === undefined) return;
    if (!isExpanded(file, overrides)) {
      setOverrides((prev) => new Map(prev).set(target, true));
      return;
    }
    const box = scroller.current;
    const el = box?.querySelector(`[data-section="${CSS.escape(target)}"]`);
    if (box === null || box === undefined || el === null || el === undefined) return;
    el.scrollIntoView({ block: "start" });
    setTarget(null);
    // 上面的区块之后还会长高（图片解码完才知道尺寸、diff 刚取回来）：这一小会儿里每次长高都把目标重新对齐到顶上，
    // 不然它会被往下推走。只盯 1.5 秒，之后不再动用户的滚动位置。观察者放在 ref 里：`setTarget(null)` 会让这个
    // effect 立刻重跑，挂在它的清理函数上就会被马上断开。
    pin.current?.disconnect();
    const until = performance.now() + 1500;
    const observer = new ResizeObserver(() => {
      if (performance.now() > until) observer.disconnect();
      else el.scrollIntoView({ block: "start" });
    });
    for (const child of Array.from(box.children)) observer.observe(child);
    pin.current = observer;
  }, [target, files, overrides]);

  const toggle = (file: ChangeFile) =>
    setOverrides((prev) => new Map(prev).set(fileKey(file), !isExpanded(file, prev)));

  const ended = detail.load.kind === "ready" && detail.load.stale instanceof HttpError && detail.load.stale.status === 404;
  const groups = fileGroups(commit === null ? files : []);
  const section = (file: ChangeFile) => (
    <FileDiffSection
      key={fileKey(file)}
      address={address}
      file={file}
      commit={commit}
      expanded={isExpanded(file, overrides)}
      onToggle={() => toggle(file)}
    />
  );
  // 顶部合计（crew-rs#441）：提交的取后端的合计，文件表还没回来时不画，免得先闪一个 +0 -0。
  const totals = commit === null ? (d === null ? null : lineTotals(files)) : shown === null ? null : lineTotals(files, shown.commit);

  return (
    <DiffCacheContext.Provider value={caches}>
      <div className="chg-page" data-address={address}>
        <div className="chg-top">
          <Hint label={name}>
            <h1 className="chg-title">{name}</h1>
          </Hint>
          {d === null ? null : (
            <span className="chg-branch">
              <GitBranch size={13} aria-hidden="true" />
              <span className="mono">{d.branch ?? t("(detached HEAD)")}</span>
            </span>
          )}
          {/* 顶部紧凑（用户 2026-12-09）：worktree 路径跟在分支后面同一行，放不下时省略号收尾；按钮在下面的概要栏里。 */}
          {d !== null ? <Hint label={d.worktree}><span className="chg-path-line faint mono">{d.worktree}</span></Hint> : null}
        </div>
        {ended ? <div className="banner">{t("This terminal has ended. The page shows the last changes that were read.")}</div> : null}
        {d !== null && d.state === "gone" ? (
          <div className="banner">{d.reason ?? t("The worktree directory of this instance no longer exists.")}</div>
        ) : null}
        <PageBody load={detail.load}>
          <div className="chg-bar">
            {commit === null ? (
              <span className="chg-showing">
                <b className="chg-subject">{t("Uncommitted changes")}</b>
                <span className="faint">{t(["{n} file", "{n} files"], { n: d?.files ?? files.length })}</span>
                {totals === null || d === null ? null : (
                  <Totals totals={totals} listing={{ truncated: d.files_truncated, listed: listedPaths(d.file_list), commit: false }} />
                )}
              </span>
            ) : (
              <span className="chg-showing">
                <GitCommitHorizontal size={14} aria-hidden="true" />
                <span className="chg-sha mono">{shown?.commit.short ?? commit.slice(0, 7)}</span>
                <b className="chg-subject">{shown?.commit.subject ?? ""}</b>
                {shown === null ? null : (
                  <span className="faint chg-when">
                    {shown.commit.author_name} · <Ago row={{ ago: agoOf(shown.commit.author_time, Date.now()) }} />
                  </span>
                )}
                {totals === null || shown === null ? null : (
                  <Totals totals={totals} listing={{ truncated: shown.files_truncated, listed: listedPaths(shown.files), commit: true }} />
                )}
              </span>
            )}
            <span className="chg-top-gap" />
            {/* 刷新 / 全部展开 / 全部收起：概要栏右端（用户 2026-12-09：从页面顶部挪下来；看提交时同样在这里）。 */}
            <div className="chg-tools" role="group" aria-label={t("Changes page actions")}>
              <Hint label={t("Refresh")}>
                <button type="button" className="icon-btn" aria-label={t("Refresh")} onClick={refresh}>
                  <RefreshCw size={14} aria-hidden="true" />
                </button>
              </Hint>
              <Hint label={t("Expand all")}>
                <button type="button" className="icon-btn" aria-label={t("Expand all")} disabled={files.length === 0} onClick={() => setOverrides(setAll(files, true))}>
                  <ChevronsUpDown size={14} aria-hidden="true" />
                </button>
              </Hint>
              <Hint label={t("Collapse all")}>
                <button type="button" className="icon-btn" aria-label={t("Collapse all")} disabled={files.length === 0} onClick={() => setOverrides(setAll(files, false))}>
                  <ChevronsDownUp size={14} aria-hidden="true" />
                </button>
              </Hint>
            </div>
          </div>
          <div className="chg-stack" ref={scroller}>
            {commit === null ? (
              <>
                {d !== null && d.file_list.length === 0 ? <p className="chg-clean muted">{t("No uncommitted changes.")}</p> : null}
                {groups.unstaged.length > 0 ? (
                  <>
                    <GroupHead count={groups.unstaged.length}>{t("Not staged")}</GroupHead>
                    {groups.unstaged.map(section)}
                  </>
                ) : null}
                {groups.staged.length > 0 ? (
                  <>
                    <GroupHead count={groups.staged.length}>{t("Staged")}</GroupHead>
                    {groups.staged.map(section)}
                  </>
                ) : null}
                {d !== null && d.files_truncated ? (
                  <p className="chg-more faint">
                    {t("Only the first {shown} of {total} files are listed. Run git status in the terminal for all of them.", {
                      shown: d.file_list.length,
                      total: d.files ?? d.file_list.length,
                    })}
                  </p>
                ) : null}
              </>
            ) : commitFiles.load.kind === "error" ? (
              <div className="chg-diff-note err">
                <FailureInline failure={{ err: commitFiles.load.error }} />
              </div>
            ) : shown === null ? (
              <p className="chg-clean muted">{t("Loading…")}</p>
            ) : (
              files.map(section)
            )}
          </div>
        </PageBody>
      </div>
    </DiffCacheContext.Provider>
  );
}

function targetOf(pick: ChangesPick | null): string | null {
  if (pick === null) return null;
  if (pick.kind === "file") return fileKey(pick);
  return pick.path === null ? null : fileKey({ path: pick.path, staged: false });
}

/** 详情第一次就没读到：整块换成说明（之后的轮询失败只在顶部提示，数据照旧显示）。 */
function PageBody({ load, children }: { load: Load<unknown>; children: ReactNode }) {
  const t = useT();
  if (load.kind === "loading") return <div className="empty muted">{t("Loading…")}</div>;
  if (load.kind === "unavailable" || load.kind === "error") {
    return (
      <div className="empty">
        <p className="chg-note-title">{t("Could not read the changes")}</p>
        {load.kind === "error" ? <FailureInline failure={{ err: load.error }} /> : null}
      </div>
    );
  }
  return <>{children}</>;
}
