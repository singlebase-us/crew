// 应用外壳：顶栏 + 左栏 + 主区域 + toast + 弹层（PLAN §4.14）。
//
// 页面之间不引路由库：主区域显示什么放在 location.hash 里（`#staff/<name>`），
// 刷新和后退都还成立。每个页面自己的状态留在页面组件里。

import { type CSSProperties, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { api } from "./api/endpoints";
import { commanderHireBody } from "./widgets/staffFormValues";
import { stepUiZoom } from "./widgets/uiPrefs";
import { type Deferred, explain } from "./api/client";
import type {
  Instances,
  OpenedShell,
  LintFinding,
  Meta,
  StaffSummary,
} from "./api/types";
import { type Route, routeHash, useAsync, useInterval, useRoute } from "./hooks";
import { useLang, useT } from "./i18n/I18nProvider";
import { appConfigStore, type ConfigNotice } from "./prefs/store";
import { useAppKeys } from "./prefs/useAppConfig";
import { useToast } from "./shell/Toast";
import { Topbar } from "./shell/Topbar";
import { AsideHead } from "./shell/AsideHead";
import { AsideHandle, useAsideWidth } from "./shell/AsideHandle";
import { Aside } from "./shell/Aside";
import { AsideFoot } from "./shell/AsideFoot";
import { useOptimisticEnds } from "./shell/useOptimisticEnds";
import { ASIDE_KEY, storedAsideOpen } from "./shell/collapse";
import { focusBeforeCollapse } from "./shell/asideFocus";
import { useEndTerminal } from "./shell/useEndTerminal";
import {
  exitsAsPageShell,
  keptShells,
  openFailure,
  shellAddresses,
  onDutyAddresses,
  shellsEndedWith,
  shellsEndingOnClose,
  splitFrom,
  startDir,
  terminalTabName,
  withOpenedShells,
} from "./shell/shells";
import { agentAddresses } from "./shell/agents";
import { afterPoll, NOTHING_SEEN, type Seen } from "./shell/gone";
import { EXIT_NOTICE_MS, exitNotice } from "./shell/exitNotice";
import { cwdFor, submitReadWanted } from "./shell/liveCwd";import { useLiveCwd } from "./shell/useLiveCwd";
import { staffOfInstanceName } from "./naming.ts";
import { useRootDirs } from "./shell/useRootDirs";
import { focusRow, rowSelector, sidebarFocusAfterChange, sidebarRows } from "./shell/focusRow";
import { instanceIcons } from "./shell/instStatus";
import { useSeen } from "./shell/useSeen";
import { useSeenWritten } from "./seenStore";
import { endingWith } from "./rowActions";
import { useStaffOrder } from "./shell/useRowOrder";
import { shownName, shownTerminal, spokenName } from "./naming";
import { wantsNativeMenu } from "./shell/nativeMenu";
import { HelpDialog } from "./shell/HelpDialog";
import { DiscardConfirmHost } from "./shell/DiscardConfirmHost";
import { FailureInline } from "./widgets/Failure";
import { OverlayScrollbar } from "./widgets/OverlayScrollbar";
import { onBackendRestarted, onServeEvent } from "./api/desktop";
import { onHcCoreRestarted } from "./api/hc";
import { clipboardChords, helpKeys, platformOf } from "./term/clipboardKeys";
import { useTheme, useThemeChoice } from "./shell/theme";
import type { TabRequest } from "./pages/StaffPage";
import { HireDialog } from "./pages/HireDialog";
import { DeleteDialog } from "./pages/DeleteDialog";
import { RenameDialog } from "./pages/RenameDialog";
import { LintDialog } from "./pages/LintDialog";
import { useDirtyOwners } from "./widgets/useDirty";
import { useKeyDispatch } from "./keys/useKeyDispatch";
import { KeymapProvider } from "./keymap/KeymapProvider";
import { labelsOf, resolveKeymap } from "./keymap/resolve";
import { ChangesRail } from "./changes/ChangesRail";
import { lanePalette } from "./changes/graph";
import { dataOf, summaryMap } from "./changes/model";
import { resolveTheme } from "./term/themes";
import { useChangesList } from "./changes/useChanges";
import { RightRail, useRail } from "./shell/RightRail";
import { railSubject } from "./shell/rail";
import { inputIntentNow, takeInputIntent } from "./keys/inputModality";
import { useInputModality } from "./keys/useInputModality";
import { type PaneDeps, PaneDepsContext, registerPanes } from "./panes";
import { zoomed } from "./term/settings";
import { useTermSettings } from "./term/useTermSettings";
import {
  type ChangesPick,
  type Content,
  activeTerminals,
  closeTarget,
  contentKey,
  contents,
  focused,
  locate,
  type OpenIntent,
  sheetOf,
  sheetsToClose,
  tabStepTarget,
} from "./workspace/model/sheets";
import { paneCanClose, paneCommand, type PaneTitle } from "./workspace/registry";
import { leafAt, leaves, neighbor } from "./workspace/model/tree";
import { useWorkspace } from "./workspace/view/useWorkspace";
import { SheetBar } from "./workspace/view/SheetBar";
import { WorkspaceView } from "./workspace/view/Workspace";

// 工作区的内容（终端、协作图、员工页、设置）经注册表渲染（PLAN §4.26）。
registerPanes();

/**
 * 地址栏 hash → 工作区内容（WK1 的桥：hash 指向什么，就打开什么）。终端内容带上 hc 的终端名
 * （`nameOf`，查不到为 `null`；布局恢复时按名接回）。
 */
function contentOf(route: Route, nameOf: (address: string) => string | null): Content | null {
  switch (route.kind) {
    case "staff":
      return { kind: "staff", name: route.name };
    case "flow":
      return { kind: "flow" };
    case "term":
      return { kind: "term", address: route.address, name: nameOf(route.address) };
    case "settings":
      return { kind: "settings", section: route.section ?? null };
    case "changes":
      return { kind: "changes", address: route.address, name: nameOf(route.address), pick: null };
    case "empty":
      return null;
  }
}

/** 地址栏要的内容是不是已经聚焦着（终端名不算：它只补不丢）。 */
function sameTarget(wanted: Content, current: Content | null): boolean {
  if (current === null || contentKey(wanted) !== contentKey(current)) return false;
  if (wanted.kind === "staff" && current.kind === "staff") return wanted.name === current.name;
  if (wanted.kind === "settings" && current.kind === "settings") return wanted.section === current.section;
  // 改动页是单例（键不带地址）：地址栏换了实例就要换内容。
  if (wanted.kind === "changes" && current.kind === "changes") return wanted.address === current.address;
  return true;
}

/** 工作区内容 → 地址栏 hash（`contentOf` 的反方向）。 */
function routeOf(content: Content): Route {
  switch (content.kind) {
    case "settings":
      return content.section === null ? { kind: "settings" } : { kind: "settings", section: content.section };
    case "term":
      return { kind: "term", address: content.address };
    case "changes":
      return { kind: "changes", address: content.address };
    default:
      return content;
  }
}

/** `/api/instances` 的轮询间隔（PLAN §4.6）。 */
const INSTANCES_MS = 3000;


export function App() {
  // 轮询失败只存原始错误：文案由 Instances 渲染时按当前语言展开，换语言既不会白跑一轮
  // 请求，已经显示的提示也会跟着变（review-w A3）。
  const t = useT();
  const lang = useLang();
  const [route, go] = useRoute();
  // 生效的明暗（画界面、挑终端配色）与设置里选的那个值（「跟随系统 / 深色 / 浅色」）。
  const theme = useTheme();
  const [themeChoice, chooseTheme] = useThemeChoice();
  const [search, setSearch] = useState("");
  const [helpOpen, setHelpOpen] = useState(false);
  const [hireOpen, setHireOpen] = useState(false);
  const [lintOpen, setLintOpen] = useState(false);
  const [deleteTarget, setDeleteTarget] = useState<string | null>(null);
  const [renameTarget, setRenameTarget] = useState<string | null>(null);
  const [asideOpen, setAsideOpen] = useState<boolean>(storedAsideOpen);
  // 收起再展开时还是拖过的宽度：宽度和折叠分开存。
  const [asideWidth, setAsideWidth] = useAsideWidth();
  // 左栏的滚动区：原生滚动条藏掉，由 `OverlayScrollbar` 画覆盖式细条（用户 2026-12-09）；
  // 细条自动隐藏（同日的「要自动隐藏」），出现状态与计时都在那个组件里。
  const asideBodyRef = useRef<HTMLDivElement>(null);

  // toast 的状态在 `main.tsx` 的 `ToastProvider` 里（WK4 评审 I1）：`App` 自己也要弹「结束失败」，
  // 而组件读不到自己返回值里才提供的 context，所以持有者提到了 `App` 外面。
  const notify = useToast();

  // app.toml 坏了、写失败（§4.36.8）：toast 在这里弹（store 不认识 toast），设置页顶部另有横幅。
  // 只在挂载时订阅一次：`t` 与 `notify` 放进 ref，切语言不会重跑 effect（否则挂载时补看视图那段
  // 会在切语言时再弹一条坏文件，把「写入被拒」那条盖掉）。启动时那次提示发生在订阅之前，所以
  // 挂载时补看一次视图；同一个 revision 只弹一次由 store 的 `notified` 与这里补看前的判断共同保证。
  const tRef = useRef(t);
  tRef.current = t;
  const notifyRef = useRef(notify);
  notifyRef.current = notify;
  useEffect(() => {
    const store = appConfigStore();
    const show = (notice: ConfigNotice) => {
      const translate = tRef.current;
      const pop = notifyRef.current;
      if (notice.kind === "broken") {
        const at =
          notice.error.line === null
            ? ""
            : translate("line {line}, column {column}: ", {
                line: notice.error.line,
                column: notice.error.column ?? 0,
              });
        pop({ text: translate("app.toml: {at}{message}", { at, message: notice.error.message }), error: true });
        return;
      }
      pop({ text: notice.hint === "" ? notice.message : `${notice.message} — ${notice.hint}`, error: true });
    };
    const off = store.onNotice(show);
    return off;
  }, []);

  const meta = useAsync<Meta>((signal) => api.meta(signal), "meta");
  const staff = useAsync<StaffSummary[]>((signal) => api.staff.list(signal), "staff");
  const lint = useAsync<LintFinding[]>((signal) => api.lint(signal), "lint");
  // 外部（CLI、MCP、终端里的 Commander）改了员工：serve 推 `staff` 事件，左栏与 lint 静默重取
  // （PLAN §4.35.7，不轮询、不靠获焦）。不进加载态、数据没变不换引用，失败时留着旧列表。
  // 订阅生效之前、serve 重启期间的变化没有事件，这两个时刻各补一次。
  useEffect(() => {
    const refresh = () => {
      staff.refresh();
      lint.refresh();
    };
    const offEvent = onServeEvent((event) => {
      if (event.topic === "staff") refresh();
    }, refresh);
    const offRestart = onBackendRestarted(refresh);
    return () => {
      offEvent();
      offRestart();
    };
  }, [staff.refresh, lint.refresh]);

  // 「正在结束」的终端（用户 2026-11-30）：左栏和协作图共用，点下去同一帧先藏起来。
  const optimisticEnds = useOptimisticEnds();

  // 在岗实例每 3 秒刷新；失败时保留上一次的数据、只显示错误，下一次成功就把树画回来
  // （Instances 在 error 非空时暂时不画实例树，旧网页也是这样）。
  const [instances, setInstances] = useState<Instances | null>(null);
  const [instancesError, setInstancesError] = useState<Deferred | null>(null);
  // 慢响应会跨过下一次轮询：上一次没回来就跳过这一轮，免得请求越堆越多。
  const instancesInFlight = useRef(false);
  const refreshInstances = useCallback(() => {
    if (instancesInFlight.current) return;
    instancesInFlight.current = true;
    api.instances()
      .then(
        (reply) => {
          setInstances(reply.data);
          setInstancesError(null);
          // 数据里已经没有的「正在结束」地址才算结束；刷新回来还列着的不放出来。
          optimisticEnds.instancesShown(reply.data);
        },
        (err: unknown) => {
          setInstancesError({ err });
        },
      )
      .finally(() => {
        instancesInFlight.current = false;
      });
  }, [optimisticEnds.instancesShown]);
  useEffect(refreshInstances, [refreshInstances]);
  // 更新 hc 后 core 重启过：左栏现在就重取，不等下一轮（PLAN §4.37.4）。
  useEffect(() => onHcCoreRestarted(refreshInstances), [refreshInstances]);
  useInterval(refreshInstances, INSTANCES_MS);

  // 组头（根节点，通常是 Commander）的目录（用户 2026-12-02）：`/api/instances` 的 `parent` 只带 `where`，
  // 没有 `cwd`，所以照标题栏的办法问 `/cwd`；30 秒一次，只问根节点。
  const rootAddresses = useMemo(
    () =>
      (instances?.tree ?? []).flatMap((group) => (group.parent === null ? [] : [group.parent.address])),
    [instances],
  );
  const rootDirs = useRootDirs(rootAddresses);

  // 工作区（PLAN §4.26）：工作区为准，地址栏是它的镜像。布局按项目根存 cookie，`/api/meta` 回来之前还不知道
  // 项目根（`undefined`），拿不到时（`null`）照常用、不存。
  const workspace = useWorkspace(meta.data?.project.root ?? (meta.error !== null ? null : undefined));
  const ws = workspace.ws;
  // 在看就写已读（PLAN §4.26「在看与已读」）；`seenWritten` 是本页刚写、轮询还没带回来的。
  useSeen(instances, ws);
  const seenWritten = useSeenWritten();
  const current = focused(ws)?.leaf.content ?? null;
  // 标题栏的目录和新 shell 的起点目录用终端「此刻」的目录（看板 #275）：焦点换了立刻读，其余终端慢轮询，
  // 开新 shell 前再读一次。读不到就退回 `/api/instances` 里的启动目录（`cwdFor` 的兜底）。
  // 轮询只问当前标签页里的终端：停放的标签页标题栏没人看，读了也是白起 `hc` 进程（V3 评审 R3）。
  const openTerminals = useMemo(
    () => contents(ws).flatMap((content) => (content.kind === "term" ? [content.address] : [])),
    [ws],
  );
  const visibleTerminals = useMemo(() => activeTerminals(ws), [ws]);
  const liveCwd = useLiveCwd(
    visibleTerminals,
    openTerminals,
    current !== null && current.kind === "term" ? current.address : null,
  );
  // 员工实例（agent）的终端从不装 shell integration，用户每发一条消息就回车一次，读回来的目录也不会变：
  // 它们的标题栏靠 2 秒 / 10 秒的轮询就够，不在回车时读（V3 评审 R6）。标签页也靠这份地址集合画机器人字形。
  const agentTerminals = useMemo(() => agentAddresses(instances?.terminals), [instances]);
  const lineSubmitted = useCallback(
    (address: string) => {
      if (submitReadWanted(agentTerminals.has(address))) liveCwd.submitted(address);
    },
    [agentTerminals, liveCwd.submitted],
  );
  // 左栏的选中（`.sel`）：当前标签页是员工页时，就是它的员工。
  const selected = current?.kind === "staff" ? current.name : null;
  // 网页新开的 shell（`crew.shell=1`）：格的关闭语义、左栏「Shell」一组、标签页确认都看它。
  // 加上这次页面里刚开出来的地址：`/api/instances` 最多 3 秒后才把它们算进 `shells`，这段空窗里
  // 格子不能画成查看格（否则一关就把 shell 留在身后）。
  const [openedShells, setOpenedShells] = useState<readonly OpenedShell[]>([]);
  const shells = useMemo(
    () => withOpenedShells(shellAddresses(instances), openedShells.map((entry) => entry.address)),
    [instances, openedShells],
  );
  // 退出时认「网页 shell」用的集合（评审 P2-1）：`/api/instances` 的 `shells` 读不到时沿用上一次读到的，
  // 口径与 X4 的 `afterPoll` 一样（读不到是「不知道」）。在提交后的 effect 里写，不在渲染期间写 ref。
  const knownShells = useRef<ReadonlySet<string>>(shells);
  useLayoutEffect(() => {
    knownShells.current = keptShells(knownShells.current, shells, Array.isArray(instances?.shells));
  });
  // 在岗集合（`onDutyAddresses`）：左栏、单个格子的关闭、整个标签页的关闭都看这一份，不另写一套。
  const onDuty = useMemo(() => onDutyAddresses(instances?.terminals ?? []), [instances]);
  // 关闭时会结束的 shell：此刻在前台跑着员工的网页 shell 不算（用户 2026-12-03），它按员工实例只断开查看。
  // 整个标签页的关闭还要看页里有没有员工格（`shellsEndedWith`，用户 2026-12-04）。
  const endsOnClose = useMemo(() => shellsEndingOnClose(shells, onDuty), [shells, onDuty]);
  // 工作区聚焦的格子 → 左栏唯一那一行（用户 2026-12-02：圈要跟着 tab / 分屏的焦点走，且只圈一行）。
  // 同一地址既是实例又是组头 / shell 时 `focusRow` 取实例行。
  const rows = useMemo(() => sidebarRows(instances, shells), [instances, shells]);
  const focusedRow = focusRow(current, rows);
  const focus = focusedRow?.kind === "term" ? focusedRow.address : null;
  const focusPlace = focusedRow?.kind === "term" ? focusedRow.place : null;
  // 那一行在 DOM 里的选择器（带 `place`，同一地址只命中被圈住的那一节）；没有对应的行是 `null`。
  const focusedSelector = focusedRow === null ? null : rowSelector(focusedRow);

  // worktree 改动（crew-rs#327，ADR 0011）：左栏徽标与侧栏的项目汇总共用一份 10 秒轮询的摘要；右侧侧栏跟着
  // 聚焦的内容走——终端格就是那个终端，整页改动页就是那一页的实例，其余（员工页、设置、协作图、空）为 `null`。
  const changesList = useChangesList();
  const changesData = dataOf(changesList.load);
  const changeSummaries = useMemo(() => summaryMap(changesData), [changesData]);
  const rail = useRail();
  // 侧栏显示哪个实例：「粘住上一个 agent」（用户 2026-12-09，取代跟随焦点；规则在 `shell/rail.ts::railSubject`）。
  // 聚焦网页 shell、设置、员工页、协作图、整页改动页时保持上一个 agent；只有聚焦另一个 agent 实例才换。上一次的
  // 结果存在 state 里，下一次判断要用它。
  const [railSticky, setRailSticky] = useState<string | null>(null);
  const railAddress = railSubject(
    railSticky,
    current === null ? null : current.kind === "term" ? { kind: "term", address: current.address } : { kind: current.kind },
    agentTerminals,
  );
  useEffect(() => {
    if (railAddress !== railSticky) setRailSticky(railAddress);
  }, [railAddress, railSticky]);

  useEffect(() => {
    if (openedShells.length === 0 || instances === null) return;
    // 只留服务端还没列出来的那些：一旦 `/api/instances` 把它列进 `shells` 或 `terminals`，它就归服务端管，
    // 这里不必再补。自己已经退出的由 `terminalsGone` 丢掉：留在表里会让下一次关格子对着一个死地址发 `kill`，
    // 白白弹一次 404（WK4 评审 P2-3）。
    const live = new Set(instances.shells?.map((entry) => entry.address) ?? []);
    const known = (address: string) =>
      live.has(address) || instances.terminals.some((terminal) => terminal.address === address);
    setOpenedShells((prev) => {
      const kept = prev.filter((entry) => !known(entry.address));
      return kept.length === prev.length ? prev : kept;
    });
  }, [instances, openedShells]);

  /**
   * 这些终端没了（§4.26 交互模型 v2「退出即移除」）：显示它们的格子直接移除，兄弟补位、标签页空了就关，
   * 不留最后画面、不盖提示层。来源有四个，都走这一条：右键「退出」成功（X2，`endedTerminal`）、程序自己
   * 退出（X1，`sessionEnded`）、恢复布局时按名也接不回（X3）、停放中的终端在轮询里消失（X4）。
   */
  const terminalsGone = useCallback(
    (gone: readonly string[]) => {
      if (gone.length === 0) return;
      workspace.closeTerminals(gone);
      setOpenedShells((prev) => {
        const kept = prev.filter((entry) => !gone.includes(entry.address));
        return kept.length === prev.length ? prev : kept;
      });
    },
    [workspace.closeTerminals],
  );

  /**
   * 右键「退出」成功（左栏的行、协作图上的节点、面板标题栏、关 shell 格，`useEndTerminal`）：立刻重读在岗
   * 列表；被结束的终端（含被组头连带结束的实例）的格子移除（用户 2026-11-30 12:34，X2，不弹退出码提示）。
   */
  const endedTerminal = useCallback(
    (ended: readonly string[]) => {
      refreshInstances();
      terminalsGone(ended);
    },
    [refreshInstances, terminalsGone],
  );

  // 停放的标签页没有实时连接，终端退出了只能靠轮询发现（X4）：上一次成功的轮询列过、这一次不再列的地址
  // 就是没了。只在 `instances` 变了（成功的轮询）时比，失败的轮询不动它；`shells` 读不到时 shell 那一组沿用上一次。
  const seenAddresses = useRef<Seen>(NOTHING_SEEN);
  useEffect(() => {
    const next = afterPoll(seenAddresses.current, instances);
    seenAddresses.current = next.seen;
    terminalsGone(next.gone);
  }, [instances, terminalsGone]);

  // 终端内容带上 hc 的终端名（恢复布局时按名接回）。shell 在 `shells` 里，不在在岗列表里。
  const terminalName = (address: string): string | null =>
    openedShells.find((entry) => entry.address === address)?.name ??
    instances?.shells?.find((entry) => entry.address === address)?.name ??
    instances?.terminals.find((entry) => entry.address === address)?.name ??
    instances?.tree?.find((group) => group.parent?.address === address)?.parent?.name ??
    null;

  /**
   * 打开一个内容（§4.26 交互模型 v2 O1–O6）：已经开着就切到它的标签页并聚焦那一格；没开着时 `tab`（默认）新开一个
   * 标签页，`left` / `right` / `up` / `down` 把那一格一分为二。永远不替换已有的格子。未保存检查只剩关员工标签页
   * 一处（`closeTab`）：员工页每个员工一个、常驻，切来切去都不丢未保存的修改。
   * `at`（叶子 id）只在拖拽时给：拆那一格、用它所在的标签页（WK5）。
   */
  const openContent = (content: Content, where: OpenIntent["where"] = "tab", at?: string, preview = true, move = false) => {
    workspace.open(at === undefined ? { content, where, preview, move } : { content, where, at, preview, move });
  };

  // 名字分层（DESIGN 第 24 条）：左栏在岗树和终端页以 title 为主名，地址只进悬浮提示。
  const staffNames = useMemo(() => (staff.data ?? []).map((entry) => entry.name), [staff.data]);
  const staffTitles = useMemo(
    () => new Map((staff.data ?? []).map((entry) => [entry.name, entry.title])),
    [staff.data],
  );
  // 员工名 → 档案里的 agent：hc 还没认出新实例的 agent 时，左栏按它画图标（用户 2026-12-09）。
  // `/api/staff` 还没回来时是空表，退回原来的行为（没有图标），不报错。
  const staffAgents = useMemo(
    () => new Map((staff.data ?? []).map((entry) => [entry.name, entry.agent])),
    [staff.data],
  );
  // 每个地址的状态图标：面板标题栏、标签页用这一份；左栏的行用同一个 `instanceIcons`（含「启动中」「等待中」，
  // 用户 2026-12-09 / 12-10）。组头要看它是不是员工（`crew.staff` 或名字对得上）。
  const instanceStatus = useMemo(
    () =>
      instanceIcons(
        instances,
        (parent) => parent.staff != null || staffOfInstanceName(parent.name, staffNames) !== null,
        seenWritten,
      ),
    [instances, staffNames, seenWritten],
  );
  // 协作图的根节点也要「title · 所在目录」：协作图拿不到员工档案，这里按实例名 / `crew.staff` 认员工、
  // 从员工档案的 title 取主名（认不出就用终端名）。左栏自己有一份同样的查找（`staffTitles` 就在手边）。
  const rootTitles = useMemo(() => {
    const out = new Map<string, string>();
    for (const group of instances?.tree ?? []) {
      const parent = group.parent;
      if (parent === null) continue;
      const staff = staffOfInstanceName(parent.name, staffNames) ?? parent.staff ?? null;
      const title = staff === null ? null : staffTitles.get(staff);
      const name = parent.alias ?? title ?? parent.name;
      if (name !== null) out.set(parent.address, name);
    }
    return out;
  }, [instances, staffNames, staffTitles]);
  // 「员工」一节的顺序放在这里而不是 `Aside`：删除成功后要顺手把名字从 cookie 里去掉。
  const [staffOrder, moveStaffOrder, forgetStaffOrder] = useStaffOrder(staffNames);
  const terminalLabel = (address: string): string | null => {
    // 前台 `crew run` 认领的网页 shell 同时也在 `terminals` 里：按在岗实例取名，和左栏一致；
    // 认领结束、label 摘掉后它只剩 shell 身份，回到 shell 名（用户 2026-12-04）。
    const terminal = instances?.terminals.find((entry) => entry.address === address);
    const shell =
      openedShells.find((entry) => entry.address === address) ??
      instances?.shells?.find((entry) => entry.address === address);
    if (terminal !== undefined || shell !== undefined) {
      // 刚开的 shell（`OpenedShell`）没有 label；已经刷新到的 `instances.shells` 里才有 `crew.alias`。
      const known = instances?.shells?.find((entry) => entry.address === address);
      return terminalTabName(
        terminal,
        shell === undefined ? undefined : { address, name: shell.name, alias: known?.alias ?? null },
        staffNames,
        staffTitles,
      );
    }
    // 不是 crew 实例、而是某组的上级（通常是 Commander）：和左栏组头一样，名字 · agent · 位置。
    const parent = instances?.tree?.find((group) => group.parent?.address === address)?.parent;
    if (parent === undefined || parent === null) return null;
    const name =
      spokenName(
        shownTerminal({ instance: parent.name, staff: parent.staff, alias: parent.alias }, staffNames, staffTitles),
      ) ??
      t("(unnamed)");
    return [name, parent.agent, parent.where].filter((part) => part).join(" · ");
  };

  /**
   * 打开一个员工（O2）：员工行、搜索框回车、招聘成功、lint 弹层、员工页里点别的员工都走这里。
   * 每个员工一个标签页：开着就跳过去，没开就新开；不再换掉别的员工页，所以也不再问「放弃未保存的修改」。
   */
  const select = (name: string) => {
    if (name === "") return;
    // 单击打开员工页先当预览（VS Code `enablePreview`，用户 2026-12-02）：编辑或双击标签才转常驻。
    workspace.open({ content: { kind: "staff", name }, where: "tab", preview: true });
  };

  // 侧栏空状态的「新建 Commander」（用户 2026-12-03）：commander 模板、界面语言的头衔，成功后打开它。
  const [creatingCommander, setCreatingCommander] = useState(false);
  const createCommander = async () => {
    if (creatingCommander) return;
    setCreatingCommander(true);
    try {
      const { data } = await api.staff.hire(commanderHireBody(t("Commander"), lang));
      notify({ text: t("Hired {name}", { name: data.name }) });
      staff.reload();
      lint.reload();
      select(data.name);
    } catch (err) {
      const problem = explain(err, t, lang);
      notify({ text: problem.hint === "" ? problem.message : `${problem.message} — ${problem.hint}`, error: true });
    } finally {
      setCreatingCommander(false);
    }
  };

  // 右键「编辑档案」：打开（或切到）这个员工的标签页，并让那一页切到档案标签（每一页自己持有小标签）。
  const tabRequestSeq = useRef(0);
  const [tabRequest, setTabRequest] = useState<TabRequest | null>(null);
  const editStaff = (name: string) => {
    tabRequestSeq.current += 1;
    setTabRequest({ name, tab: "profile", seq: tabRequestSeq.current });
    select(name);
  };

  // 点实例行 = 切到这个终端：已开着就切到它的标签页并聚焦那一格，否则新开一个标签页（O1）。
  const openTerminal = (address: string, where: OpenIntent["where"] = "tab", preview = true, move = false) => {
    if (address === "") return;
    // 网页 shell 一律常驻（规则④）：从「Shell」组点开也不进预览位，否则下一次单击会把它顶掉。
    const shell = shells.has(address);
    openContent({ kind: "term", address, name: terminalName(address) }, where, undefined, preview && !shell, move);
  };

  /**
   * 整页改动页（crew-rs#327）：徽标、右键「Changes」、侧栏都走这里。同一个实例开着就切过去，`pick` 换成这一次的
   * 定位（`merged`）；没开着时和单击终端行一样先当预览。
   */
  const openChanges = (address: string, pick: ChangesPick | null = null) => {
    if (address === "") return;
    openContent({ kind: "changes", address, name: terminalName(address), pick });
  };

  // 右键「向右 / 向下分屏打开」：这个终端已经开着时搬到那一侧，而不是像单击那样跳过去（`OpenIntent.move`）。
  const splitTerminal = (address: string, where: "right" | "down") => openTerminal(address, where, true, true);

  const openFlow = () => {
    if (current?.kind === "flow") return;
    openContent({ kind: "flow" });
  };

  // 去设置页也一样：设置页不是「放弃编辑」的借口。
  const openSettings = () => {
    if (current?.kind === "settings") return;
    openContent({ kind: "settings", section: null });
  };

  // 从设置页返回：回到最近用过的另一个标签页（设置页现在常驻，不再靠「替掉它的那个内容」记着）。
  const leaveSettings = () => {
    const back = ws.recent.find((id) => id !== ws.active);
    if (back !== undefined) {
      workspace.activate(back);
      return;
    }
    const at = focused(ws);
    if (at !== null) workspace.close(at.leaf.id);
  };

  /**
   * 标签栏上显示什么名字（§4.26「标签页两类」）：整页标签页就是那一页的标题，分屏标签页看它聚焦的面板。
   * 员工页按 DESIGN 第 24 条给 title 加员工名；终端沿用左栏的叫法。
   */
  const tabLabel = (content: Content): string => {
    switch (content.kind) {
      case "staff": {
        const shown = shownName({ title: staffTitles.get(content.name) ?? null, staff: content.name, instance: null });
        return spokenName(shown) ?? content.name;
      }
      case "flow":
        return t("Team flow");
      case "settings":
        return t("Settings");
      case "term":
        return terminalLabel(content.address) ?? content.address;
      case "changes":
        return t("Changes · {name}", { name: terminalLabel(content.address) ?? content.name ?? content.address });
    }
  };

  // 异步回调（会话结束的通知、等完未保存检查的关标签页）要读「此刻」的数据，不是创建回调那一次渲染的。
  // 提交之后再写，不在渲染期间写 ref（评审 P3）。
  const latest = useRef({
    label: terminalLabel,
    ws,
    shells: knownShells.current,
    onDuty,
    pending: optimisticEnds.ending.pending,
    t,
  });
  useLayoutEffect(() => {
    latest.current = {
      label: terminalLabel,
      ws,
      shells: knownShells.current,
      onDuty,
      pending: optimisticEnds.ending.pending,
      t,
    };
  });

  /**
   * 关掉一个面板（§4.26 交互模型 v2 C1、C2）：右上是 × 的查看格只断开（终端照常运行），电源图标的 shell
   * 格一起结束——面板立刻移除，`kill` 在后台跑。都不确认。shell 自己退出时格子已经被移除，走不到这里。
   */
  /**
   * 用户刚关了标签页或格子（用户 2026-12-03：关掉之后焦点应落到相邻的标签）：模型已经激活了相邻的那一页
   * （`closeSheet` 的 `neighborAfterClose`），这里让下一次渲染之后的键盘焦点也进它的内容（终端就进 xterm）。
   * 被点的 × 随标签一起没了，不搬的话焦点掉到 `body`，键盘输入哪儿都不去。终端自己退出这类非用户操作不设它。
   */
  const focusAfterClose = useRef(false);
  const closePane = (leafId: string) => {
    const leaf = ws.sheets.flatMap((sheet) => leaves(sheet.root)).find((entry) => entry.id === leafId);
    const content = leaf?.content;
    focusAfterClose.current = true;
    workspace.close(leafId);
    if (content === undefined || content.kind !== "term" || !endsOnClose.has(content.address)) return;
    void endTerminal(content.address, [content.address]);
  };

  /**
   * 标签上的 ×、Ctrl+Shift+W：关掉整个标签页（C3），里面每一格按 C1 / C2——shell 一起结束、其余只断开，都不
   * 确认（2026-12-01 取代「含 shell 先确认」；含正在跑前台程序的 shell 也不问）。**页里有员工格时一个 shell
   * 都不结束**（用户 2026-12-04，`shellsEndedWith`）。只有员工页的未保存检查还在（§4.26 里仅有的两处之一）。
   */
  const closeSheets = (ids: readonly string[]) => {
    void (async () => {
      for (const sheetId of ids) {
        const sheet = latest.current.ws.sheets.find((entry) => entry.id === sheetId);
        // 固定页不关（用户 2026-12-02）：`sheetsToClose` 已经跳过它们，这里再挡一次（含 shell 的固定页同样受保护）。
        if (sheet === undefined || sheet.pinned) continue;
        // 员工页的未保存检查：没通过就留着这一页，其余照关（不弹确认，§4.26）。
        const inside = leaves(sheet.root).map((leaf) => leaf.content);
        let ok = true;
        for (const content of inside) {
          if (!(await paneCanClose(content))) {
            ok = false;
            break;
          }
        }
        if (!ok) continue;
        // 检查可能等了很久：按此刻的标签页、`shells`、在岗集合与「正在结束」集合算要结束哪些（评审 P2）。
        const now = latest.current;
        const still = now.ws.sheets.find((entry) => entry.id === sheetId);
        if (still === undefined) continue;
        const ending = shellsEndedWith(still, now.shells, now.onDuty, now.pending);
        focusAfterClose.current = true;
        workspace.closeSheet(sheetId);
        for (const address of ending) void endTerminal(address, [address]);
      }
    })();
  };
  const closeTab = (sheetId: string) => closeSheets(sheetsToClose(ws, "close", sheetId));
  const closeOtherTabs = (sheetId: string) => closeSheets(sheetsToClose(ws, "close-others", sheetId));
  const closeAllTabs = () => closeSheets(sheetsToClose(ws, "close-all", ""));

  // 正在开 shell：双击「＋」、连点两个分屏按钮时不并发发两个 `POST /api/terminals`。
  const openingShell = useRef(false);
  // 刚由用户点名新开出来的内容（内容键）：`openShell` 写，换内容的 effect 取一次。
  const freshContent = useRef<string | null>(null);

  /**
   * 新开一个 shell（PLAN §4.26 WB1）：起点目录是聚焦终端的 cwd（协作图、员工页、设置、空工作区时
   * 省略，由服务端用项目根）。成功后把它当终端内容打开——内容唯一键是 `term:<地址>`，所以连开两次
   * 不会互相顶掉。失败用常驻错误提示（message + hint），不弹确认。
   *
   * `from` 是「按哪个内容取起点目录」：默认是当前聚焦的内容，分屏时传那一格自己的内容——`workspace.focus`
   * 要下一次渲染才生效，这里读 `current` 会拿到上一个聚焦格（WK4 评审 I2）。
   */
  const openShell = (where: OpenIntent["where"], from: Content | null = current) => {
    if (openingShell.current) return;
    openingShell.current = true;
    // 起点目录取那个终端「此刻」的目录（看板 #275）：用户可能刚在里面 `cd` 过，`/api/instances` 的 `cwd`
    // 只是启动目录。读不到就用启动目录（`null` 时服务端用项目根）。
    const launch = startDir(from, instances);
    const source = from !== null && from.kind === "term" ? from.address : null;
    const startDirNow =
      source === null ? Promise.resolve(launch) : liveCwd.read(source).then((live) => live ?? launch);
    startDirNow
      .then((cwd) => api.terminal.open(cwd))
      .then(
        (reply) => {
          const shell = reply.data;
          setOpenedShells((prev) => (prev.some((entry) => entry.address === shell.address) ? prev : [...prev, shell]));
          // 回复里带着起点目录，直接记下来：新格子不用再问一次 `/cwd`（看板 #275）。
          liveCwd.remember(shell.address, shell.cwd);
          // 网页 shell 一律常驻，从不当预览（用户 2026-12-02：预览是给「看一眼」的实例准备的）。
          const content = { kind: "term" as const, address: shell.address, name: shell.name };
          // 新开的内容自己拿焦点（复审 P2，照 VS Code）：换内容的 effect 会把它当「用户点名新开」，
          // 即使快捷键是在左栏行上按的。记内容键而不是布尔值，期间别的更换不会误用这个标记。
          freshContent.current = contentKey(content);
          workspace.open({ content, where, preview: false });
          // 左栏「Shell」一组也立刻列出它，不等下一次 3 秒轮询。
          refreshInstances();
        },
        (err: unknown) => {
          const problem = openFailure(explain(err, t, lang));
          notify({ text: t(problem.msg, problem.params), error: true });
        },
      )
      .finally(() => {
        openingShell.current = false;
      });
  };

  /**
   * 「＋」与 Ctrl+Shift+T：新标签页 + 新 shell（§4.26）。为什么不是新开一个「空标签页」：标签页里
   * 没有 shell 就只是一个空面板，用户要的是能敲字的终端。
   */
  const newTab = () => {
    openShell("tab");
  };

  /**
   * 地址栏与工作区同步（§4.26「路由」）：地址栏是聚焦内容的镜像；外部改了地址栏（直达链接、后退、
   * verify-crew）= 对它的内容发一次「打开」。cookie 读完（`ready`）才处理地址栏的初始内容，免得被恢复
   * 出来的布局盖掉；初始内容处理过之后才开始写镜像，免得一上来就把直达链接清掉。
   */
  const [mirroring, setMirroring] = useState(false);
  useEffect(() => {
    if (!workspace.ready) return;
    if (!mirroring) setMirroring(true);
    const wanted = contentOf(route, terminalName);
    if (wanted === null || sameTarget(wanted, current)) return;
    workspace.open({ content: wanted, where: "tab", preview: true });
    // 只跟地址栏走：工作区自己变了由下面的镜像写回地址栏，不在这里再打开一遍。
  }, [route, workspace.ready]);
  useEffect(() => {
    if (!mirroring) return;
    const target: Route = current === null ? { kind: "empty" } : routeOf(current);
    if (routeHash(target) !== routeHash(route)) go(target);
  }, [current, mirroring]);

  // 恢复布局之后，在岗列表第一次回来时对一遍：按名接回，接不回的直接去掉那一格、不握手（§4.26 交互模型
  // v2 X3）。用 state 而不是 ref：接回做完要重新渲染一次，等着的面板才会去连。
  const [rebound, setRebound] = useState(false);
  useEffect(() => {
    if (rebound || !workspace.restored || (instances === null && instancesError === null)) return;
    setRebound(true);
    if (instances === null) return;
    const live = [
      ...instances.terminals.map((entry) => ({ address: entry.address, name: entry.name ?? null, shell: false })),
      ...instances.tree.flatMap((group) =>
        group.parent === null ? [] : [{ address: group.parent.address, name: group.parent.name, shell: false }],
      ),
      // 网页 shell 只按地址接回：它们也进在线列表（地址还在就不动），但标成 shell、不参与按名接回（评审 R1）。
      ...(instances.shells ?? []).map((entry) => ({ address: entry.address, name: entry.name ?? null, shell: true })),
    ];
    terminalsGone(workspace.rebind(live));
  }, [instances, instancesError, workspace.restored, rebound]);

  // 面板标题栏与右键「退出」：和左栏行、协作图节点同一个动作。
  const endTerminal = useEndTerminal(optimisticEnds.ending, endedTerminal);

  /**
   * 程序自己退出了（X1，会话收到关闭码 4000，或握手被拒而画面读得到）：移除格子；退出码非零时右下角弹一条
   * 约 5 秒自动消失的提示（不是常驻错误 toast，不抢焦点）。用户自己结束的（右键「退出」、关 shell 格，还在
   * 「正在结束」集合里）不弹（X2）。网页新开的 shell 自己退出也不弹（用户 2026-12-09）；在它里面前台
   * `crew run` 的员工崩掉要弹，那种地址此刻在在岗集合里（`onDuty`），按员工实例算。面板按这个回调
   * 订阅会话，所以它是稳定的引用，最新的数据从 `latest` 读。
   */
  const sessionEnded = useCallback(
    (address: string, exitCode: number | null) => {
      const context = latest.current;
      terminalsGone([address]);
      refreshInstances();
      if (context.pending.has(address)) return;
      const saved = contents(context.ws).find((content) => content.kind === "term" && content.address === address);
      const name = context.label(address) ?? (saved?.kind === "term" ? saved.name : null) ?? address;
      const pageShell = exitsAsPageShell(context.shells, context.onDuty, address);
      const notice = exitNotice(name, exitCode, pageShell);
      if (notice !== null) notify({ text: context.t(notice.msg, notice.params), ms: EXIT_NOTICE_MS });
    },
    [terminalsGone, refreshInstances, notify],
  );
  const instanceTree = instances?.tree ?? [];
  const endFromPane = useCallback(
    (address: string) => {
      // 组头（上级终端）会连带结束整组；实例连带结束它的子树（hc 的 die_with_parent）。和左栏一样先藏起来。
      const group = instanceTree.find((entry) => entry.parent?.address === address);
      const ended =
        group === undefined
          ? endingWith(address, instanceTree.flatMap((entry) => entry.children))
          : [address, ...group.children.flatMap((node) => endingWith(node.address, [node]))];
      void endTerminal(address, ended);
    },
    [endTerminal, instanceTree],
  );
  const terminalTitle = (address: string): PaneTitle => {
    const terminal = instances?.terminals.find((entry) => entry.address === address);
    // 状态用 `instanceStatus`（左栏、面板标题栏、标签页同一份）：这一格自己的终端（没有终端时看组头），
    // 不借上级的状态——刚启动的实例要显示「启动中」，而不是 Commander 的 working（用户 2026-12-09）；
    // 自己不在工作、下级在工作时是「等待中」（用户 2026-12-10）。
    const icon = instanceStatus.get(address) ?? null;
    return {
      name: terminalLabel(address) ?? address,
      // 目录用终端此刻的目录（看板 #275）：读到了显示读到的，没读到（还没读 / 读失败）退回启动目录。
      cwd: cwdFor(
        liveCwd.dirs,
        address,
        terminal?.cwd ??
          openedShells.find((entry) => entry.address === address)?.cwd ??
          instances?.shells?.find((entry) => entry.address === address)?.cwd ??
          null,
      ),
      status: icon === null ? null : { name: icon.name, cls: icon.cls, label: t(icon.label) },
      // 网页新开的 shell：名字前加「shell」标签，关闭按钮是电源图标（关闭 = 结束这个 shell）。
      // 里面前台跑着员工时按员工实例画：× 与「终端继续运行」（`endsOnClose`，用户 2026-12-03）。
      shell: endsOnClose.has(address),
      closes: endsOnClose.has(address) ? "end" : "detach",
    };
  };

  // 右键：浏览器自己的菜单（返回 / 刷新 / 另存为）在应用界面上没有用，换成行自己的菜单
  // （用户 2026-11-30）；输入框、编辑器保留系统菜单，否则复制粘贴就没了（终端有自己的菜单，
  // 见 `term/TermPane.tsx`）。行自己的 `onContextMenu` 先 `preventDefault` 再 `stopPropagation`，
  // 所以这里只需要管空白处。
  useEffect(() => {
    const onContextMenu = (event: MouseEvent) => {
      if (wantsNativeMenu(event.target as Element | null)) return;
      event.preventDefault();
    };
    window.addEventListener("contextmenu", onContextMenu);
    return () => window.removeEventListener("contextmenu", onContextMenu);
  }, []);

  // 焦点进入内容（用户 2026-12-02）：点左栏的行、切标签 / 切格子之后，橙色焦点圈不能留在左栏。
  // 照 VS Code：打开的内容拿到焦点，左栏只保留选中样式。终端格交给 xterm 的输入框；整页（员工页、
  // 设置、协作图）交给 `main`（`tabIndex={-1}`，不参与 Tab，只接程序化焦点）。
  const focusContent = useCallback(() => {
    const input = document.querySelector<HTMLElement>('.pane[data-focused="true"] .xterm-helper-textarea');
    if (input !== null) {
      input.focus();
      return;
    }
    document.getElementById("main")?.focus({ preventScroll: true });
  }, []);

  // 按钮卸载后让焦点跟到另一颗按钮。收起时要在隐藏左栏、卸载手柄前接住其中的焦点。
  const focusToggle = useRef(false);
  const setAside = useCallback((next: boolean) => {
    const active = document.activeElement;
    const focus = focusBeforeCollapse(!next, active === null ? null : {
      id: active.id,
      inPanel: active.closest("#aside") !== null,
      onHandle: active.closest(".aside-handle") !== null,
    });
    focusToggle.current = focus === "toggle";
    if (focus === "content") focusContent();
    setAsideOpen(next);
    try {
      localStorage.setItem(ASIDE_KEY, next ? "0" : "1");
    } catch {
      // 隐私模式：不记住，不影响这次折叠。
    }
  }, [focusContent]);
  const toggleAside = () => setAside(!asideOpen);
  useEffect(() => {
    if (!focusToggle.current) return;
    focusToggle.current = false;
    document.getElementById("aside-toggle")?.focus();
  }, [asideOpen]);

  // 右侧侧栏的开关同左栏：按钮在侧栏顶部（开着）或顶栏右端（收起），按完的那个随即卸载，焦点跟到另一个上；
  // 收起时焦点在右栏里（文件行、历史行、宽度手柄）就先交给内容，不掉到 body（快捷键、窄窗遮罩都走这里）。
  const focusRailToggle = useRef(false);
  const toggleRail = () => {
    const active = document.activeElement;
    const focus = focusBeforeCollapse(
      rail.open,
      active === null ? null : { id: active.id, inPanel: active.closest("#rail") !== null, onHandle: active.closest(".rail-handle") !== null },
      ["rail-toggle", "rail-branch"],
      inputIntentNow().pointer,
    );
    focusRailToggle.current = focus === "toggle";
    if (focus === "content") focusContent();
    rail.setOpen(!rail.open);
  };
  useEffect(() => {
    if (!focusRailToggle.current) return;
    focusRailToggle.current = false;
    document.getElementById("rail-toggle")?.focus();
  }, [rail.open]);

  // 员工搜索框在左栏底部（§4.26）：`/` 要先展开左栏再聚焦它，否则焦点落在 hidden 的输入框上，什么也不会发生。
  const wantSearch = useRef(false);
  const focusSearch = () => {
    const input = document.getElementById("search");
    if (input !== null && !input.closest("[hidden]")) {
      input.focus();
      return;
    }
    wantSearch.current = true;
    setAside(true);
  };
  useEffect(() => {
    if (!wantSearch.current) return;
    wantSearch.current = false;
    document.getElementById("search")?.focus();
  }, [asideOpen]);

  const currentKey = current === null ? "" : contentKey(current);
  // 这次换内容是「指针」还是「键盘」触发的（复审 2-2）：指针 → 焦点进内容；键盘 → 焦点留在
  // 那一行上，否则送进 xterm 后 Tab 被当输入发给程序，只用键盘的人出不来（WCAG 2.1.2）。
  // 指针由这个 hook 记，键盘由 `useKeyDispatch` 记（应用快捷键在它那里就被吞掉，见复审 2-4）。
  useInputModality();
  // 换内容（切标签、切格子、从地址栏进来）：键盘焦点只在「按下那一刻在左栏行上」时才动（复审 2-1）：
  // 终端退出这类非用户操作换内容时，正在搜索框 / 按钮上的焦点不能被搬走。
  // 只看内容键变化：`focusedSelector` 会因为数据刷新（实例从组头变成实例行）而变，不能因此再搬一次焦点。
  const lastContentKey = useRef<string | null>(null);
  useEffect(() => {
    const openedContent = freshContent.current === currentKey;
    freshContent.current = null;
    if (lastContentKey.current === currentKey) return;
    lastContentKey.current = currentKey;
    const intent = takeInputIntent();
    const target = sidebarFocusAfterChange({
      pointer: intent.pointer,
      focusWasInRow: intent.inRow,
      hasRow: focusedSelector !== null && document.querySelector(focusedSelector) !== null,
      openedContent,
    });
    if (target === "content") {
      focusContent();
      return;
    }
    if (target === "row" && focusedSelector !== null) {
      document.querySelector<HTMLElement>(focusedSelector)?.focus();
    }
  }, [currentKey, focusContent, focusedSelector]);
  // 用户关了标签页 / 格子：焦点进新的当前内容（见 `focusAfterClose`）。放在上一个 effect 之后：
  // 换内容时它可能按「按下那一刻在左栏」把焦点还给左栏行，关闭动作的落点以这里为准。
  useEffect(() => {
    if (!focusAfterClose.current) return;
    focusAfterClose.current = false;
    focusContent();
  }, [ws, focusContent]);

  // 左栏的「已打开」标记：工作区里已经有这个终端（§4.26「左栏」）。用内容键，`term:<地址>`。
  const openKeys = useMemo(() => new Set(contents(ws).map((content) => contentKey(content))), [ws]);

  // 标签上的未保存圆点（视觉稿 2026-12-01）：哪个员工有未保存的修改。key 的格式由 `widgets/dirty.ts`
  // 约定（最后一段是员工名），这里不再自己切字符串。
  const dirtyOwners = useDirtyOwners();
  const dirtyStaff = useMemo(() => new Set(dirtyOwners), [dirtyOwners]);
  const tabDirty = useCallback((content: Content) => content.kind === "staff" && dirtyStaff.has(content.name), [dirtyStaff]);

  // 员工页里的写操作（保存档案、编辑 profile）之后：重取员工列表与 lint（那一页的详情它自己重取）。
  const reloadStaff = useCallback(() => {
    staff.reload();
    lint.reload();
  }, [staff.reload, lint.reload]);

  const visible = useMemo(() => {
    const list = staff.data ?? [];
    const needle = search.trim().toLowerCase();
    if (!needle) return list;
    return list.filter(
      (entry) =>
        entry.name.toLowerCase().includes(needle) || (entry.title ?? "").toLowerCase().includes(needle),
    );
  }, [staff.data, search]);

  // 顶栏徽章：有 lint 问题时显示条数；读取失败显示 lint ?；没问题时不占位。
  // lint 徽章三态（视觉稿 2026-12-01）：还没读到 → 不出现；读到且干净 → `ok`（勾图标）；
  // 有问题 → 数字；读取失败 → `error`。
  const lintBadge =
    lint.error !== null
      ? "error"
      : lint.data === null
        ? null
        : lint.data.length > 0
          ? lint.data.length
          : "ok";

  // 全局快捷键（PLAN §4.6、§4.26）：全应用唯一的按键分发在 `keys/`，这里只决定命令怎么执行。
  // 缩放只有一份（改之前每个终端页各挂一份监听，开几个就放大几级）。
  const [termSettings, updateTermSettings] = useTermSettings();
  // 有效键表（PLAN §4.39）：按平台的默认键，再套 app.toml 的 `[keys]`（手改即时生效；文件读不出时
  // `store.keys()` 保留上一份好的）。按键分发、帮助弹层、按钮提示、设置页都查它。
  const platform = platformOf(navigator.platform);
  const rawKeys = useAppKeys();
  const resolvedKeymap = useMemo(() => resolveKeymap(rawKeys, platform, clipboardChords(platform)), [rawKeys, platform]);
  const keymap = resolvedKeymap.keymap;
  // 提交图泳道颜色跟终端配色走；changes 目录不直接 import term。
  const laneColors = useMemo(() => lanePalette(resolveTheme(termSettings, theme).colors as Record<string, unknown>), [termSettings, theme]);
  useKeyDispatch({
    keymap,
    zoomActive: current?.kind === "term",
    paneActive: current !== null,
    searchId: "search",
    run(command, steps = 1) {
      switch (command.kind) {
        case "ui-zoom":
          stepUiZoom(command.action, steps);
          return true;
        case "zoom":
          updateTermSettings((previous) => {
            let next = previous;
            for (let i = 0; i < steps; i++) next = zoomed(next, command.action);
            return next;
          });
          return true;
        // Ctrl/⌘+S 交给当前内容（员工页保存文档）；只在那一页的档案标签上生效（编辑器只在那时登记，旧版行为）。
        case "save":
          return current !== null && paneCommand(current, { kind: "save" });
        case "escape":
          return current !== null && paneCommand(current, { kind: "escape" });
        // Ctrl+Shift+W 关闭聚焦格子所在的整个标签页（用户 2026-12-04）：关哪一层由 `closeTarget` 定，`close-tab`
        // 给整页，与点标签上的 × 同一条路径（`closeSheets`）：固定页不关，员工页先过未保存检查。面板标题栏的
        // 关闭按钮与右键「关闭面板」仍只关一格（`close-pane`）。
        case "close-tab": {
          const target = closeTarget(ws, "close-tab");
          if (target === null) return false;
          if (target.kind === "sheet") closeTab(target.id);
          else closePane(target.id);
          return true;
        }
        case "toggle-sidebar":
          toggleAside();
          return true;
        case "focus-search":
          focusSearch();
          return true;
        case "search-escape":
          document.getElementById("search")?.blur();
          return true;
        // 搜索框里的 Enter 直接进第一个可见员工并让出焦点，回到页面上继续用键盘。
        case "search-enter": {
          const first = visible[0];
          if (first === undefined) return false;
          select(first.name);
          document.getElementById("search")?.blur();
          return true;
        }
        // Ctrl+Shift+T：新标签页 + 新 shell（后端 WB1 还没合并，先只提示一句）。
        case "new-tab":
          newTab();
          return true;
        // Ctrl+Shift+G：协作图。已开着就跳过去并聚焦（`open` 先按内容键查），没开就新开一个常驻标签页（不占预览位）。
        case "open-flow":
          if (current?.kind !== "flow") openContent({ kind: "flow" }, "tab", undefined, false);
          return true;
        case "cycle-tab":
          // 只有一个标签页时没有可切的，但按键仍然算处理了：不吞掉的话 `Tab` 会作为 0x09 发给终端（§4.26）。
          if (ws.sheets.length >= 2) workspace.cycle(command.step);
          return true;
        // Ctrl+\ / Ctrl+K Ctrl+\：拆一格，新格子里新开 shell，与标题栏的分屏按钮是同一个动作（§4.26）。
        case "split-pane": {
          const at = focused(ws);
          if (at === null) return false;
          const from = splitFrom(ws, at.leaf.id);
          workspace.focus(at.leaf.id);
          openShell(command.direction, from);
          return true;
        }
        // Ctrl+1…8：聚焦这一页的第 N 格，顺序从左到右、从上到下（`leaves`，同 VS Code 的组编号）。
        case "focus-pane": {
          const sheet = ws.sheets.find((entry) => entry.id === ws.active);
          const leaf = sheet === undefined ? null : leafAt(sheet.root, command.index);
          if (leaf === null) return false;
          workspace.focus(leaf.id);
          return true;
        }
        // Ctrl+K Ctrl+方向键：聚焦那一侧的相邻格（贴边时没有邻格，按键仍然算处理了）。
        case "focus-side": {
          const at = focused(ws);
          if (at === null) return false;
          const next = neighbor(at.sheet.root, at.leaf.id, command.side);
          if (next !== null) workspace.focus(next);
          return true;
        }
        // Ctrl+Alt+方向键：把聚焦格搬到那一侧。每格只有一个内容，所以「搬过去」= 与邻格换位置（`shiftPane`）。
        case "move-pane": {
          const at = focused(ws);
          if (at === null) return false;
          workspace.shiftPane(at.leaf.id, command.side);
          return true;
        }
        case "help":
          setHelpOpen(true);
          return true;
        // Ctrl+Alt+B：右侧侧栏（同 VS Code 的 Secondary Side Bar）。
        case "toggle-rail":
          toggleRail();
          return true;
      }
    },
  });

  // 面板内容要用的应用数据（`panes/deps.ts`）。
  const paneDeps: PaneDeps = {
    staff: {
      meta: meta.data,
      lint: lint.data ?? [],
      tabRequest,
      onOpenStaff: select,
      onDelete: (name) => setDeleteTarget(name),
      onRename: (name) => setRenameTarget(name),
      onReload: reloadStaff,
    },
    flow: {
      onOpenTerminal: openTerminal,
      rootDirs,
      rootTitles,
      staffAgents,
      statuses: instances === null ? null : instanceStatus,
      onOpenProfile: select,
      onEnded: endedTerminal,
      ending: optimisticEnds.ending,
      onFlowShown: optimisticEnds.flowShown,
    },
    term: {
      label: terminalLabel,
      uiTheme: theme,
      titleOf: terminalTitle,
      // 恢复出来的面板等在岗列表回来、接回做完再连；接不回的已经被去掉了。
      ready: rebound,
      end: endFromPane,
      ended: sessionEnded,
      // 目录（V3）：终端报的 OSC 当场换；回车 150 ms 后读一次；重连上了焦点格立刻读一次。
      // 三个都是 `useLiveCwd` 里稳定的 `useCallback`，面板按它们订阅，不会每次渲染都重订。
      cwdReported: liveCwd.reported,
      lineSubmitted,
      reattached: liveCwd.reattached,
    },
    settings: { theme: themeChoice, onTheme: chooseTheme, onBack: leaveSettings },
    changes: { label: terminalLabel },
  };

  // 帮助弹层的复制粘贴键位跟着页面所在的系统走（用户 2026-12-04），与终端里的判断是同一份。
  const help = helpKeys(platform);
  // 空工作区那句提示的键位从键表取；解绑了就不提键（PLAN §4.39.6）。
  const newShellKey = labelsOf(keymap, "new_shell_tab")[0];

  return (
    <KeymapProvider resolved={resolvedKeymap}>
      <div
        className={["app", asideOpen ? "" : "aside-hidden", rail.open ? "rail-open" : ""].filter(Boolean).join(" ")}
        style={{ "--aside-w": `${asideWidth}px`, "--rail-w": `${rail.width}px` } as CSSProperties}
      >
        {/* 左栏占满左侧整个高度（用户 2026-11-30，像 herdr app）：顶部是收起按钮和应用名，
            顶栏只在右侧主区上方。收起时面板仍挂着（只是 hidden），在岗树的展开状态不丢。 */}
        <aside id="aside" hidden={!asideOpen}>
          {asideOpen ? <AsideHead onCollapse={toggleAside} /> : null}
          <div className="aside-body" ref={asideBodyRef}>
            <Aside
              rootDirs={rootDirs}
              instances={instances}
              error={instancesError}
              staffNames={staffNames}
              staffTitles={staffTitles}
              staffAgents={staffAgents}
              selected={selected}
              focus={focus}
              focusPlace={focusPlace}
              staff={staff.data}
              visible={visible}
              lint={lint.data ?? []}
              onTerminal={(address) => {
                openTerminal(address);
                // 这一行已经开着、而且就是当前聚焦格时内容键不变，上面的 effect 不会跑：指针点击在这里
                // 补一次焦点。键盘（Enter）不搬——焦点留在行上，Tab 还能走（复审 2-2）。
                if (inputIntentNow().pointer) requestAnimationFrame(focusContent);
              }}
              onSplit={splitTerminal}
              onOpenTab={(address) => openTerminal(address, "tab", false)}
              openKeys={openKeys}
              onOpenProfile={(name) => {
                select(name);
                // 已经是这个员工的标签页时内容键不变，也把焦点送进内容（只限指针）。
                if (inputIntentNow().pointer) requestAnimationFrame(focusContent);
              }}
              onEdit={editStaff}
              onDelete={setDeleteTarget}
              onCreateCommander={() => void createCommander()}
              creatingCommander={creatingCommander}
              order={staffOrder}
              onMove={moveStaffOrder}
              onEnded={endedTerminal}
              ending={optimisticEnds.ending}
              onRenamed={refreshInstances}
              onHire={() => setHireOpen(true)}
              changes={{ byAddress: changeSummaries, open: (address) => openChanges(address) }}
            />
            <OverlayScrollbar target={asideBodyRef} />
          </div>
          {/* 左栏底部的四个按钮：鼠标点了之后焦点交回内容，不留焦点框（crew-rs#435，同左栏行的 `focusContent`）；
              弹层先接住内容上的焦点，关掉时还回内容。键盘按的焦点留在按钮上（Tab 还能接着走）。 */}
          <AsideFoot
            settingsActive={route.kind === "settings"}
            onSettings={() => {
              openSettings();
              if (inputIntentNow().pointer) requestAnimationFrame(focusContent);
            }}
            flowActive={route.kind === "flow"}
            onFlow={() => {
              openFlow();
              if (inputIntentNow().pointer) requestAnimationFrame(focusContent);
            }}
            lintBadge={lintBadge}
            onLint={() => {
              if (inputIntentNow().pointer) focusContent();
              setLintOpen(true);
            }}
            onHelp={() => {
              if (inputIntentNow().pointer) focusContent();
              setHelpOpen(true);
            }}
            search={search}
            onSearch={setSearch}
          />
        </aside>
        {asideOpen ? <AsideHandle width={asideWidth} onWidth={setAsideWidth} /> : null}
        <div className="main-col">
          <Topbar
            asideOpen={asideOpen}
            onShowAside={toggleAside}
            tabs={
              <SheetBar
                ws={ws}
                label={tabLabel}
                dirty={tabDirty}
                agentTerminal={(content) => content.kind === "term" && agentTerminals.has(content.address)}
                startingTerminal={(content) => content.kind === "term" && instanceStatus.get(content.address)?.name === "starting"}
                onActivate={workspace.activate}
                onClose={closeTab}
                onCloseOthers={closeOtherTabs}
                onCloseAll={closeAllTabs}
                onRename={workspace.renameSheet}
              onCommit={workspace.commitPreview}
                onPin={workspace.setPinned}
                onNew={newTab}
                onMove={workspace.moveSheet}
                onDropPane={workspace.movePaneToTab}
                // 标签名取自实例与员工数据；两边都有结果（拿到或失败）之前，名字和图标还会换，不做位置动画。
                motion={(instances !== null || instancesError !== null) && (staff.data !== null || staff.error !== null)}
              />
            }
            railOpen={rail.open}
            onToggleRail={toggleRail}
          />
          {staff.error !== null ? (
            <div className="banner">
              {t("Failed to load staff: ")}
              <FailureInline failure={staff.error} />
            </div>
          ) : null}
          <main id="main" tabIndex={-1}>
            <PaneDepsContext.Provider value={paneDeps}>
              <WorkspaceView
                ws={ws}
                empty={
                  <div className="empty muted">{newShellKey === undefined
                    ? t("Select a terminal on the left.")
                    : t("Select a terminal on the left, or press {keys} for a new shell.", { keys: newShellKey })}</div>
                }
                open={workspace.open}
                focus={workspace.focus}
                close={closePane}
                setRatio={workspace.setRatio}
                commitPreview={workspace.commitPreview}
                onSplit={(leafId, direction) => {
                  // 分屏 = 在这个格子里新开一个 shell（§4.26 WK4）：起点目录取这个终端自己的 cwd。
                  const from = splitFrom(ws, leafId);
                  workspace.focus(leafId);
                  openShell(direction, from);
                }}
                drag={{
                  // 左栏的一行拖到某一格上 = 在那儿打开它（§4.26 WK5）：`where` 就是落点那一侧。
                  dropRow: (address, at, side) => openContent({ kind: "term", address, name: terminalName(address) }, side, at.leafId),
                  movePane: (leafId, at, side) => workspace.movePane(leafId, at.sheetId, at.leafId, side),
                }}
                shiftSteps={(leafId) => {
                  const sheet = sheetOf(ws, leafId);
                  if (sheet === null) return { left: false, right: false, up: false, down: false };
                  return {
                    left: neighbor(sheet.root, leafId, "left") !== null,
                    right: neighbor(sheet.root, leafId, "right") !== null,
                    up: neighbor(sheet.root, leafId, "up") !== null,
                    down: neighbor(sheet.root, leafId, "down") !== null,
                  };
                }}
                tabSteps={(leafId) => ({
                  prev: tabStepTarget(ws, leafId, -1) !== null,
                  next: tabStepTarget(ws, leafId, 1) !== null,
                })}
                onShiftPane={workspace.shiftPane}
                onMoveToTab={(leafId, step) => {
                  const target = tabStepTarget(ws, leafId, step);
                  if (target !== null) workspace.movePaneToTab(leafId, target);
                }}
              />
            </PaneDepsContext.Provider>
          </main>
        </div>
        {/* 右侧侧栏（ADR 0011 §3.11）：和左栏对称，是 `.app` 的第三列、从窗口顶到底（用户 2026-12-09）。 */}
        {rail.open ? (
          <RightRail
            title={t("Changes")}
            rail={rail}
            onHide={toggleRail}
            branch={railAddress === null ? null : { name: terminalLabel(railAddress) ?? railAddress, branch: changeSummaries.get(railAddress)?.branch ?? null }}
          >
            <ChangesRail
              address={railAddress}
              list={changesList.load}
              label={(address) => terminalLabel(address) ?? address}
              onOpen={openChanges}
              laneColors={laneColors}
            />
          </RightRail>
        ) : null}
      </div>
      {helpOpen ? (
        <HelpDialog
          copyKey={help.copy}
          pasteKey={help.paste}
          onClose={() => setHelpOpen(false)}
          onCustomize={() => {
            setHelpOpen(false);
            openContent({ kind: "settings", section: "keys" });
            // 设置页已经停在这一节时内容没变，`KeysSection` 的 focus effect 不会再跑：弹层还焦点之后再放到标题上。
            requestAnimationFrame(() => {
              const head = document.querySelector<HTMLElement>("#settings-keys h2");
              head?.scrollIntoView({ block: "start" });
              head?.focus();
            });
          }}
        />
      ) : null}
      {hireOpen ? (
        <HireDialog
          agents={meta.data?.agents ?? ["pi", "claude", "codex"]}
          meta={meta.data}
          onClose={() => setHireOpen(false)}
          onHired={(name, available) => {
            setHireOpen(false);
            staff.reload();
            lint.reload();
            if (available) select(name);
          }}
        />
      ) : null}
      {deleteTarget === null ? null : (
        <DeleteDialog
          name={deleteTarget}
          onClose={() => setDeleteTarget(null)}
          onDeleted={() => {
            const name = deleteTarget;
            setDeleteTarget(null);
            forgetStaffOrder(name);
            staff.reload();
            lint.reload();
            // DeleteDialog 提交前已经问过「放弃未保存的修改」，这里直接关掉这个员工的标签页（每个员工一个，O2；
            // 用户 2026-11-30：回到别的标签页或空状态，从左侧再选一个）。
            const page = locate(ws, `staff:${name}`);
            if (page !== null) workspace.close(page.leaf.id);
          }}
        />
      )}
      {renameTarget === null ? null : (
        <RenameDialog
          name={renameTarget}
          onClose={() => setRenameTarget(null)}
          onRenamed={(renamed) => {
            setRenameTarget(null);
            forgetStaffOrder(renamed.from);
            staff.reload();
            lint.reload();
            // 旧名的员工页已经读不到了（404）：关掉它、打开新名的（弹层提交前已问过未保存修改）。
            const page = locate(ws, `staff:${renamed.from}`);
            if (page !== null) workspace.close(page.leaf.id);
            select(renamed.name);
          }}
        />
      )}
      {lintOpen ? (
        <LintDialog
          findings={lint.data}
          error={lint.error}
          staffNames={(staff.data ?? []).map((entry) => entry.name)}
          onOpenStaff={(name) => {
            setLintOpen(false);
            select(name);
          }}
          onClose={() => setLintOpen(false)}
        />
      ) : null}
      {/* 放在最后：从删除弹层里再问「放弃修改吗」时，确认框叠在删除弹层上面。 */}
      <DiscardConfirmHost />
    </KeymapProvider>
  );
}
