// 右侧侧栏里的内容（ADR 0011 §3.11）：跟着聚焦格子里的终端走，列这个实例的分支、↑↓、改动文件、commit；
// 点一行在主区开整页改动页并定位到那一行（侧栏里不画 diff：宽度放不下）。空态各说清是哪种情形，
// 数字不可信时不显示成「干净」。只在侧栏展开时挂载，所以收起时不轮询详情。

import * as Tabs from "@radix-ui/react-tabs";
import { GitBranch, Maximize2 } from "lucide-react";
import { type ReactNode, useEffect, useLayoutEffect, useRef, useState } from "react";
import type { ChangesList, ChangesSummary, CommitLog } from "../api/types";
import { useT } from "../i18n/I18nProvider";
import { FailureInline } from "../widgets/Failure";
import { ChangesBadge } from "./ChangesBadge";
import { Ago, FileRow, GroupHead } from "./ChangeLists";
import { changedInstances, type ChangesPick, commitRows, fileGroups, type Load, railView, summaryBadge, summaryBadgeable } from "./model";
import { CommitGraphCell } from "./CommitGraph";
import { graphRows } from "./graph";
import { useChangesDetail, useCommitLog, type Polled } from "./useChanges";
import { railHold, type RailMemory, railScope, successfulHead } from "./loadState";
import { readPref, writePref } from "../i18n/prefs";
import { Hint } from "../widgets/Tooltip";

export interface ChangesRailProps {
  /** 聚焦格子里的终端；聚焦的不是终端时为 `null`。 */
  address: string | null;
  list: Load<ChangesList>;
  /** 地址 → 给人看的名字（同标签页 / 左栏）。 */
  label: (address: string) => string;
  /** 在主区打开这个实例的整页改动页；`pick` 定位到某个文件 / commit。 */
  onOpen: (address: string, pick: ChangesPick | null) => void;
  /** 提交图的泳道颜色（当前终端主题的 ANSI 色，`graph.ts::lanePalette`）。 */
  laneColors: readonly string[];
}

export function ChangesRail({ address, list, label, onOpen, laneColors }: ChangesRailProps) {
  const t = useT();
  // 只给改动列表里认得、数字可信的实例取详情：网页 shell、已删除的 worktree、接口不存在时一个请求都不发。
  const known = list.kind === "ready" && address !== null ? list.data.worktrees.find((entry) => entry.address === address) : undefined;
  const detail = useChangesDetail(known !== undefined && summaryBadgeable(known) ? address : null);
  const freshDetail = detail.load.kind === "ready" && detail.load.data.address === address ? detail.load.data : null;
  // 同一个 worktree 的实例之间切换不重新加载（crew-rs#438，PLAN §4.40.5）：新实例的详情回来之前先显示哪一份，
  // 规则见 `loadState.ts::railHold` / `heldDetail`。渲染时就算（同样的输入结果相同），不等 effect。
  const memory = useRef<RailMemory>({ shown: null, roots: new Map() });
  const held = railHold(memory.current, address, freshDetail, known);
  const view = railView(address, list, detail.load, held);
  const displayed = view.kind === "detail" ? view.detail : null;
  // 历史的键用详情最近一次成功的 `head`（PLAN §4.40.5）：详情失败、载入中、实例记了 `budget` 没取时沿用上一次的。
  const rememberedHeads = useRef(new Map<string, string | null>());
  useLayoutEffect(() => {
    if (address !== null) successfulHead(rememberedHeads.current, address, detail.load);
  }, [address, detail.load]);
  // 渲染时就算出来（不等 effect）：换了地址的这一次渲染不能拿上一个实例的 `head` 去取历史；接着显示上一份时用那一份的。
  const historyHead = address === null ? null : displayed !== null ? displayed.head : (rememberedHeads.current.get(address) ?? null);
  // 历史按 worktree 走：请求键、已加载到多少条、`History` 的挂载键都用它，同 worktree 切换时列表与滚动不动。
  const scope = displayed !== null ? railScope(displayed.address, displayed.worktree) : railScope(address ?? "", address === null ? undefined : memory.current.roots.get(address));
  const [historyPage, setHistoryPage] = useState<{ scope: string; limit: number } | null>(null);
  const [tab, chooseTab] = useRailTab();
  const limit = historyPage !== null && historyPage.scope === scope ? historyPage.limit : PAGE;
  const log = useCommitLog(tab === "history" ? (displayed?.address ?? address) : null, scope, historyHead, limit);

  switch (view.kind) {
    case "no-terminal":
      return <ProjectSummary list={list} label={label} onOpen={onOpen} />;
    case "unavailable":
      return (
        <RailNote heading={t("Changes are not available")}>
          {t("This crew serve does not report worktree changes yet. Run git status in the terminal instead.")}
        </RailNote>
      );
    case "loading":
      return <RailNote heading={null}>{t("Loading…")}</RailNote>;
    case "failed":
      return (
        <RailNote heading={t("Could not read the changes")}>
          <FailureInline failure={{ err: view.error }} />
        </RailNote>
      );
    case "not-instance":
      return (
        <RailNote heading={t("No worktree for this terminal")}>
          {view.reason ?? t("Changes are shown for crew instances started in a git worktree. This terminal is not one of them.")}
        </RailNote>
      );
    case "gone":
      return (
        <RailNote heading={t("Worktree removed")} head={<InstanceHead summary={view.summary} name={label(view.summary.address)} />}>
          {view.summary.reason ?? t("The worktree directory of this instance no longer exists.")}
        </RailNote>
      );
    case "unknown":
      return (
        <RailNote heading={t("Changes unknown")} head={<InstanceHead summary={view.summary} name={label(view.summary.address)} />}>
          {view.summary.reason ?? t("crew could not count the changes this time; it tries again in 10 seconds.")}
        </RailNote>
      );
    case "detail":
      break;
  }

  const d = view.detail;
  const groups = fileGroups(d.file_list);
  const more = (d.files ?? 0) - d.file_list.length;
  return (
    <div className="chg-rail-body">
      <InstanceHead summary={d} name={label(d.address)} onOpenPage={() => onOpen(d.address, null)} />
      {view.stale === null ? null : (
        <div className="chg-stale">
          <FailureInline failure={{ err: view.stale }} />
        </div>
      )}
      {/* 「改动 | 历史」一次只看一个（用户 2026-12-09：不要上下两块同时摆着），Radix Tabs 给键盘（←/→ 切换）与读屏语义；
          上次选的哪个记在界面偏好里。没选中的那一面不挂载：在「改动」时不取历史。 */}
      {/* `activationMode="automatic"`：←/→ 移焦点的同时就选中，所以键盘焦点永远落在选中的那一个上——选中态（底部强调线）
          加上 `:focus-visible` 的底色就是焦点指示，这两个按钮因此不再画全局的方框（用户 2026-12-09，见 app.css 的 `.rail-tabs`）。
          改成 manual 的话焦点会离开选中项，到时必须把方框加回来。 */}
      <Tabs.Root
        className="rail-tabs-root"
        value={tab}
        activationMode="automatic"
        onValueChange={(value) => chooseTab(value === "history" ? "history" : "changes")}
      >
        <Tabs.List className="tabs rail-tabs" aria-label={t("Changes or history")}>
          <Tabs.Trigger value="changes" className="tab">
            {t("Changes")}
            <span className="chg-group-n">{d.files ?? d.file_list.length}</span>
          </Tabs.Trigger>
          <Tabs.Trigger value="history" className="tab">
            {t("History")}
          </Tabs.Trigger>
        </Tabs.List>
        <Tabs.Content value="changes" className="rail-tab-body" tabIndex={-1}>
          {d.file_list.length === 0 ? <p className="chg-clean muted">{t("No uncommitted changes.")}</p> : null}
          {groups.unstaged.length > 0 ? (
            <section aria-labelledby="rail-unstaged">
              <GroupHead id="rail-unstaged" count={groups.unstaged.length}>
                {t("Not staged")}
              </GroupHead>
              {groups.unstaged.map((file) => (
                <FileRow key={`w:${file.path}`} file={file} onPick={(f) => onOpen(d.address, { kind: "file", path: f.path, staged: false })} />
              ))}
            </section>
          ) : null}
          {groups.staged.length > 0 ? (
            <section aria-labelledby="rail-staged">
              <GroupHead id="rail-staged" count={groups.staged.length}>
                {t("Staged")}
              </GroupHead>
              {groups.staged.map((file) => (
                <FileRow key={`s:${file.path}`} file={file} onPick={(f) => onOpen(d.address, { kind: "file", path: f.path, staged: true })} />
              ))}
            </section>
          ) : null}
          {d.files_truncated && more > 0 ? <p className="chg-more faint">{t(["+{n} more file", "+{n} more files"], { n: more })}</p> : null}
        </Tabs.Content>
        <Tabs.Content value="history" className="rail-tab-body" tabIndex={-1}>
          <History
            key={scope}
            head={historyHead}
            log={log}
            limit={limit}
            onMore={() => setHistoryPage({ scope, limit: Math.min(limit + PAGE, MAX_HISTORY) })}
            laneColors={laneColors}
            onPick={(sha) => onOpen(d.address, { kind: "commit", sha, path: null })}
          />
        </Tabs.Content>
      </Tabs.Root>
    </div>
  );
}

const TAB_KEY = "crew-rail-tab";
type RailTab = "changes" | "history";

/** 上次选的是「改动」还是「历史」（界面偏好）；没有或认不出时是「改动」。 */
function useRailTab(): [RailTab, (tab: RailTab) => void] {
  const [tab, setTab] = useState<RailTab>(() => (readPref(TAB_KEY) === "history" ? "history" : "changes"));
  const choose = (next: RailTab) => {
    setTab(next);
    writePref(TAB_KEY, next);
  };
  return [tab, choose];
}

const PAGE = 30;
const MAX_HISTORY = 1000;

/**
 * 本分支的提交历史（`git log HEAD`，新的在前；每行左边一格提交图，泳道见 `graph.ts`；用户 2026-12-09：只看本分支自己，不和别的分支比）。点一个提交在
 * 主区整页看它的改动。滚到底自动多取 30 条（`MoreSentinel`）。
 */
function History({ head, log, limit, onMore, laneColors, onPick }: {
  head: string | null;
  log: Polled<CommitLog>;
  limit: number;
  onMore: () => void;
  laneColors: readonly string[];
  onPick: (sha: string) => void;
}) {
  const t = useT();
  const last = useRef<CommitLog | null>(null);
  const data = log.load.kind === "ready" ? log.load.data : null;
  // 同一个 HEAD 加载更多时保留已显示的列表。
  useLayoutEffect(() => {
    if (data !== null) last.current = data;
  }, [data]);
  const shown = data ?? last.current;
  if (head === null) return <p className="chg-clean muted">{t("No commits yet.")}</p>;
  if (log.load.kind === "error" && shown === null) {
    return (
      <p className="chg-more err">
        <FailureInline failure={{ err: log.load.error }} />
      </p>
    );
  }
  if (shown === null) return <p className="chg-clean muted">{t("Loading…")}</p>;
  const rows = commitRows(shown.commits, Date.now());
  const graph = graphRows(shown.commits);
  if (rows.length === 0) return <p className="chg-clean muted">{t("No commits yet.")}</p>;
  return (
    <div className="chg-history">
      {rows.map((row, i) => (
        <Hint key={row.sha} label={`${row.short} ${row.subject} — ${row.author}`}>
          <button
            type="button"
            className="chg-row chg-commit chg-hist"
            data-sha={row.sha}
            aria-label={`${row.short} ${row.subject} — ${row.author}`}
            onClick={() => onPick(row.sha)}
          >
            {graph.rows[i] === undefined ? null : (
              <CommitGraphCell row={graph.rows[i]} width={graph.width} merge={(shown.commits[i]?.parents.length ?? 0) > 1} colors={laneColors} />
            )}
            <span className="chg-sha mono">{row.short}</span>
            <span className="chg-subject">{row.subject}</span>
            <span className="chg-when faint">
              <Ago row={row} />
            </span>
          </button>
        </Hint>
      ))}
      {shown.has_more && limit < MAX_HISTORY ? (
        log.load.kind === "error" ? (
          <button type="button" className="btn chg-more-btn" onClick={log.refresh}>
            {t("Retry")}
          </button>
        ) : (
          <MoreSentinel armed={log.load.kind === "ready"} limit={limit} onMore={onMore} />
        )
      ) : null}
    </div>
  );
}

/**
 * 历史列表底部的哨兵（crew-rs#435：去掉「加载更早的提交」按钮）：滚到看得见它就多取一批。只在上一批已经回来
 * （`armed`）时观察，所以同一个 `limit` 只发一次；`limit` 变了重新观察，新一批回来后它若仍在视野里（列表比侧栏短）
 * 会立刻再取下一批。占位高度固定、不写「载入中」，免得每批回来时底部一闪、列表跳动。
 */
function MoreSentinel({ armed, limit, onMore }: { armed: boolean; limit: number; onMore: () => void }) {
  const ref = useRef<HTMLDivElement>(null);
  const onMoreRef = useRef(onMore);
  useLayoutEffect(() => {
    onMoreRef.current = onMore;
  });
  useEffect(() => {
    const node = ref.current;
    if (!armed || node === null) return;
    let fired = false;
    const observer = new IntersectionObserver((entries) => {
      if (fired || !entries.some((entry) => entry.isIntersecting)) return;
      fired = true;
      observer.disconnect();
      onMoreRef.current();
    });
    observer.observe(node);
    return () => observer.disconnect();
  }, [armed, limit]);
  return <div ref={ref} className="chg-more-sentinel" aria-hidden="true" />;
}

/** 侧栏顶部：实例名、分支、相对基线的 ↑↓；整页按钮。 */
function InstanceHead({ summary, name, onOpenPage }: { summary: ChangesSummary; name: string; onOpenPage?: () => void }) {
  const t = useT();
  return (
    <div className="chg-rail-head">
      <div className="chg-rail-name">
        <Hint label={name}>
          <span className="chg-rail-title">{name}</span>
        </Hint>
        {onOpenPage === undefined ? null : (
          <Hint label={t("Open the changes page")}>
            <button
              type="button"
              className="icon-btn"
              aria-label={t("Open the changes page of {name}", { name })}
              onClick={onOpenPage}
            >
              <Maximize2 size={13} aria-hidden="true" />
            </button>
          </Hint>
        )}
      </div>
      <div className="chg-rail-branch faint">
        <GitBranch size={12} aria-hidden="true" />
        <span className="mono">{summary.branch ?? t("(detached HEAD)")}</span>
        {summary.kind === "checkout" ? <span className="chg-tag">{t("project checkout")}</span> : null}
      </div>
      {summary.state === "gone" ? null : (
        <div className="chg-rail-sum">
          <span>{t(["{n} uncommitted file", "{n} uncommitted files"], { n: summaryBadge(summary) ?? 0 })}</span>
        </div>
      )}
    </div>
  );
}

function RailNote({ heading, head, children }: { heading: string | null; head?: ReactNode; children: ReactNode }) {
  return (
    <div className="chg-rail-body">
      {head}
      <div className="chg-note">
        {heading === null ? null : <p className="chg-note-title">{heading}</p>}
        <p className="muted">{children}</p>
      </div>
    </div>
  );
}

/** 没有聚焦终端时：项目里有改动的实例各一行，点一行开它的整页。 */
function ProjectSummary({ list, label, onOpen }: Pick<ChangesRailProps, "list" | "label" | "onOpen">) {
  const t = useT();
  if (list.kind === "unavailable") {
    return (
      <RailNote heading={t("Changes are not available")}>
        {t("This crew serve does not report worktree changes yet. Run git status in the terminal instead.")}
      </RailNote>
    );
  }
  if (list.kind !== "ready") return <RailNote heading={null}>{t("Loading…")}</RailNote>;
  const rows = changedInstances(list.data);
  return (
    <div className="chg-rail-body">
      <div className="chg-note">
        <p className="chg-note-title">{t("No agent instance selected yet")}</p>
        <p className="muted">{t("Focus the terminal of an agent instance; this panel then keeps showing its changes until you focus another agent.")}</p>
      </div>
      <GroupHead count={rows.length}>{t("Instances with changes")}</GroupHead>
      {rows.length === 0 ? <p className="chg-clean muted">{t("No instance has changes.")}</p> : null}
      {rows.map((entry) => (
        <div key={entry.address} className="chg-row chg-inst">
          <button type="button" className="chg-inst-name" onClick={() => onOpen(entry.address, null)}>
            {label(entry.address)}
            <span className="faint mono">{entry.branch ?? ""}</span>
          </button>
          <ChangesBadge summary={entry} name={label(entry.address)} onOpen={() => onOpen(entry.address, null)} />
        </div>
      ))}
    </div>
  );
}
