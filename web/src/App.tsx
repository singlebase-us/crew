// 应用外壳：顶栏 + 左栏 + 主区域 + toast + 弹层（PLAN §4.14）。
//
// 页面之间不引路由库：主区域显示什么放在 location.hash 里（`#staff/<name>`），
// 刷新和后退都还成立。每个页面自己的状态留在页面组件里。

import { type CSSProperties, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { api } from "./api/endpoints";
import type { Deferred } from "./api/client";
import type {
  Instances,
  LintFinding,
  Meta,
  StaffDetail,
  StaffSummary,
} from "./api/types";
import { type Route, useAsync, useInterval, useRoute } from "./hooks";
import { useT } from "./i18n/I18nProvider";
import { ToastContext, ToastHost, type ToastMessage } from "./shell/Toast";
import { Topbar } from "./shell/Topbar";
import { AsideHead } from "./shell/AsideHead";
import { AsideHandle, useAsideWidth } from "./shell/AsideHandle";
import { Aside } from "./shell/Aside";
import { useOptimisticEnds } from "./shell/useOptimisticEnds";
import { useStaffOrder } from "./shell/useRowOrder";
import { shownTerminal, spokenName } from "./naming";
import { wantsNativeMenu } from "./shell/nativeMenu";
import { HelpDialog } from "./shell/HelpDialog";
import { DiscardConfirmHost } from "./shell/DiscardConfirmHost";
import { FailureInline } from "./widgets/Failure";
import { useTheme } from "./shell/theme";
import type { Tab } from "./pages/StaffPage";
import { HireDialog } from "./pages/HireDialog";
import { DeleteDialog } from "./pages/DeleteDialog";
import { LintDialog } from "./pages/LintDialog";
import { confirmDiscard } from "./widgets/dirty";
import { useKeyDispatch } from "./keys/useKeyDispatch";
import { type PaneDeps, PaneDepsContext, registerPanes } from "./panes";
import { zoomed } from "./term/settings";
import { useTermSettings } from "./term/useTermSettings";
import { type Content, focused, staffIn } from "./workspace/model/sheets";
import { paneCommand } from "./workspace/registry";
import { useWorkspace } from "./workspace/view/useWorkspace";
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
    case "empty":
      return null;
  }
}

/** 工作区内容 → 地址栏 hash（`contentOf` 的反方向）。 */
function routeOf(content: Content): Route {
  switch (content.kind) {
    case "settings":
      return content.section === null ? { kind: "settings" } : { kind: "settings", section: content.section };
    case "term":
      return { kind: "term", address: content.address };
    default:
      return content;
  }
}

/** `/api/instances` 的轮询间隔（PLAN §4.6）。 */
const INSTANCES_MS = 3000;

/** 左栏折叠状态（localStorage，刷新不丢）。存 `"1"` 表示折叠。 */
const ASIDE_KEY = "crew-aside-collapsed";

function storedAsideOpen(): boolean {
  try {
    return localStorage.getItem(ASIDE_KEY) !== "1";
  } catch {
    return true;
  }
}

export function App() {
  // 轮询失败只存原始错误：文案由 Instances 渲染时按当前语言展开，换语言既不会白跑一轮
  // 请求，已经显示的提示也会跟着变（review-w A3）。
  const t = useT();
  const [route, go] = useRoute();
  const [theme, chooseTheme] = useTheme();
  const [search, setSearch] = useState("");
  const [tab, setTab] = useState<Tab>("profile");
  const [toast, setToast] = useState<ToastMessage | null>(null);
  const [helpOpen, setHelpOpen] = useState(false);
  const [hireOpen, setHireOpen] = useState(false);
  const [lintOpen, setLintOpen] = useState(false);
  const [deleteTarget, setDeleteTarget] = useState<string | null>(null);
  const [asideOpen, setAsideOpen] = useState<boolean>(storedAsideOpen);
  // 收起再展开时还是拖过的宽度：宽度和折叠分开存。
  const [asideWidth, setAsideWidth] = useAsideWidth();

  const notify = useCallback((message: ToastMessage) => setToast(message), []);
  const closeToast = useCallback(() => setToast(null), []);

  const meta = useAsync<Meta>((signal) => api.meta(signal), "meta");
  const staff = useAsync<StaffSummary[]>((signal) => api.staff.list(signal), "staff");
  const lint = useAsync<LintFinding[]>((signal) => api.lint(signal), "lint");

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
  useInterval(refreshInstances, INSTANCES_MS);

  /**
   * 右键「退出」成功（左栏的行或协作图上的节点，`useEndTerminal`）：立刻重读在岗列表；如果正
   * 开着被结束的终端页（含被组头连带结束的实例），直接回主区空状态，不留最后画面、不盖提示层
   * （用户 2026-11-30 12:34）。实例自己退出 / 连接断开时的提示层不变。
   */
  const endedTerminal = useCallback(
    (ended: readonly string[]) => {
      refreshInstances();
      if (route.kind === "term" && ended.includes(route.address)) go({ kind: "empty" });
    },
    [refreshInstances, route, go],
  );

  // 工作区：跟着 hash 走（PLAN §4.26）。终端内容带上 hc 的终端名。
  const terminalName = (address: string): string | null =>
    instances?.terminals.find((entry) => entry.address === address)?.name ??
    instances?.tree?.find((group) => group.parent?.address === address)?.parent?.name ??
    null;
  const ws = useWorkspace(contentOf(route, terminalName));
  const current = focused(ws)?.leaf.content ?? null;
  // 员工页是哪个员工，以工作区里的员工内容为准（架构评审 W3），不看地址栏：以后员工页在后台常驻时，
  // hash 跟着聚焦变成 `#term/…`，员工页的数据也不跟着换。
  const staffName = staffIn(ws)?.name ?? null;

  // 左栏高亮、j / k 的起点：聚焦的是员工页时，就是它的员工。
  const selected = current?.kind === "staff" ? current.name : null;
  // 切员工之前先过未保存检查：正在编辑、还没保存的内容不要静默丢掉（旧网页行为）。
  const select = useCallback(
    (name: string) => {
      if (name === "") return;
      if (name === selected) {
        go({ kind: "staff", name });
        return;
      }
      // 确认框要等用户点，所以这里不阻塞调用方：选了「继续编辑」就不动路由。
      void confirmDiscard().then((ok) => {
        if (ok) go({ kind: "staff", name });
      });
    },
    [go, selected],
  );

  // 右键「编辑档案」：先切到档案标签再选中，这样选中同一个员工时标签也会回来。
  const editStaff = useCallback(
    (name: string) => {
      setTab("profile");
      select(name);
    },
    [select],
  );

  // 名字分层（DESIGN 第 24 条）：左栏在岗树和终端页以 title 为主名，地址只进悬浮提示。
  const staffNames = useMemo(() => (staff.data ?? []).map((entry) => entry.name), [staff.data]);
  const staffTitles = useMemo(
    () => new Map((staff.data ?? []).map((entry) => [entry.name, entry.title])),
    [staff.data],
  );
  // 「员工」一节的顺序放在这里而不是 `Aside`：删除成功后要顺手把名字从 cookie 里去掉。
  const [staffOrder, moveStaffOrder, forgetStaffOrder] = useStaffOrder(staffNames);
  const terminalLabel = (address: string): string | null => {
    const terminal = instances?.terminals.find((entry) => entry.address === address);
    if (terminal !== undefined)
      return spokenName(shownTerminal({ instance: terminal.name, staff: terminal.staff }, staffNames, staffTitles));
    // 不是 crew 实例、而是某组的上级（通常是 Commander）：和左栏组头一样，名字 · agent · 位置。
    const parent = instances?.tree?.find((group) => group.parent?.address === address)?.parent;
    if (parent === undefined || parent === null) return null;
    const name =
      spokenName(shownTerminal({ instance: parent.name, staff: parent.staff }, staffNames, staffTitles)) ??
      t("(unnamed)");
    return [name, parent.agent, parent.where].filter((part) => part).join(" · ");
  };

  // 去协作图同样先过未保存检查。
  // 看终端（PLAN §4.23）也先过未保存检查：切走会卸载编辑器。
  const openTerminal = useCallback(
    (address: string) => {
      if (address === "") return;
      void confirmDiscard().then((ok) => {
        if (ok) go({ kind: "term", address });
      });
    },
    [go],
  );

  const openFlow = useCallback(() => {
    if (route.kind === "flow") return;
    void confirmDiscard().then((ok) => {
      if (ok) go({ kind: "flow" });
    });
  }, [go, route.kind]);

  // 去设置页也一样：设置页不是「放弃编辑」的借口。
  const openSettings = useCallback(() => {
    if (route.kind === "settings") return;
    void confirmDiscard().then((ok) => {
      if (ok) go({ kind: "settings" });
    });
  }, [go, route.kind]);

  // 从设置页返回时回到刚才那一页：员工或终端（hash 里只有当前页面，所以要自己记一个）。
  const lastPage = useRef<Route | null>(null);
  useEffect(() => {
    if (route.kind === "staff" || route.kind === "term") lastPage.current = route;
  }, [route]);
  const leaveSettings = useCallback(() => {
    go(lastPage.current ?? { kind: "empty" });
  }, [go]);

  // 右键：浏览器自己的菜单（返回 / 刷新 / 另存为）在应用界面上没有用，换成行自己的菜单
  // （用户 2026-11-30）；输入框、编辑器、终端保留系统菜单，否则复制粘贴就没了。行自己的
  // `onContextMenu` 先 `preventDefault` 再 `stopPropagation`，所以这里只需要管空白处。
  useEffect(() => {
    const onContextMenu = (event: MouseEvent) => {
      if (wantsNativeMenu(event.target as Element | null)) return;
      event.preventDefault();
    };
    window.addEventListener("contextmenu", onContextMenu);
    return () => window.removeEventListener("contextmenu", onContextMenu);
  }, []);

  // 收起按钮在左栏顶部、展开按钮在顶栏左端，按完的那个随即卸载：焦点原来在按钮上的话，
  // 跟到另一个上，键盘用户不至于掉回 body。
  const focusToggle = useRef(false);
  const toggleAside = useCallback(() => {
    focusToggle.current = document.activeElement?.id === "aside-toggle";
    setAsideOpen((open) => {
      try {
        localStorage.setItem(ASIDE_KEY, open ? "1" : "0");
      } catch {
        // 隐私模式：不记住，不影响这次折叠。
      }
      return !open;
    });
  }, []);
  useEffect(() => {
    if (!focusToggle.current) return;
    focusToggle.current = false;
    document.getElementById("aside-toggle")?.focus();
  }, [asideOpen]);

  const loadDetail = useMemo(
    () => (staffName === null ? null : (signal: AbortSignal) => api.staff.get(staffName, signal)),
    [staffName],
  );
  const detail = useAsync<StaffDetail>(loadDetail, `staff:${staffName ?? ""}`);
  // 换了员工，标签回到档案。只跟员工页的名字：数据到达时不要再重置一次，
  // 否则用户在加载期间点过的标签会被第二次重置掉（评审 S1）。
  useEffect(() => setTab("profile"), [staffName]);

  // 详情页里的写操作（保存档案、编辑 profile、删除员工）之后：重取详情、员工列表与 lint。
  const reloadStaff = useCallback(() => {
    detail.reload();
    staff.reload();
    lint.reload();
  }, [detail.reload, staff.reload, lint.reload]);

  const visible = useMemo(() => {
    const list = staff.data ?? [];
    const needle = search.trim().toLowerCase();
    if (!needle) return list;
    return list.filter(
      (entry) =>
        entry.name.toLowerCase().includes(needle) || (entry.title ?? "").toLowerCase().includes(needle),
    );
  }, [staff.data, search]);

  // 选中行始终在视野里：j / k 连按时列表不会跑出屏幕（旧网页用 scrollIntoView({block:"nearest"})）。
  useEffect(() => {
    if (selected === null) return;
    document
      .querySelector(`#staff .row[data-name="${CSS.escape(selected)}"]`)
      ?.scrollIntoView({ block: "nearest" });
  }, [selected]);

  // 顶栏徽章：有 lint 问题时显示条数；读取失败显示 lint ?；没问题时不占位。
  const lintBadge = lint.error !== null ? "error" : lint.data !== null && lint.data.length > 0 ? lint.data.length : null;

  // 全局快捷键（PLAN §4.6、§4.26）：全应用唯一的按键分发在 `keys/`，这里只决定命令怎么执行。
  // 缩放只有一份（改之前每个终端页各挂一份监听，开几个就放大几级）。
  const [, updateTermSettings] = useTermSettings();
  useKeyDispatch({
    zoomActive: current?.kind === "term",
    searchId: "search",
    run(command, steps = 1) {
      switch (command.kind) {
        case "zoom":
          updateTermSettings((previous) => {
            let next = previous;
            for (let i = 0; i < steps; i++) next = zoomed(next, command.action);
            return next;
          });
          return true;
        // Ctrl/⌘+S 交给当前内容（员工页保存文档），只在档案标签上（旧版行为）。
        case "save":
          return tab === "profile" && current !== null && paneCommand(current, { kind: "save" });
        case "escape":
          return current !== null && paneCommand(current, { kind: "escape" });
        case "focus-search":
          document.getElementById("search")?.focus();
          return true;
        case "search-escape":
          document.getElementById("search")?.blur();
          return true;
        // 搜索框里的 Enter 直接进第一个可见员工并让出焦点，这样 j / k 立刻可用。
        case "search-enter": {
          const first = visible[0];
          if (first === undefined) return false;
          select(first.name);
          document.getElementById("search")?.blur();
          return true;
        }
        case "help":
          setHelpOpen(true);
          return true;
        case "staff-step": {
          if (visible.length === 0) return false;
          const at = visible.findIndex((entry) => entry.name === selected);
          // 没有选中时 j 从第一个开始、k 从最后一个开始；选中后到哪一头就停在哪一头。
          const next =
            at < 0
              ? visible[command.step > 0 ? 0 : visible.length - 1]
              : visible[Math.min(Math.max(at + command.step, 0), visible.length - 1)];
          if (next !== undefined) select(next.name);
          return true;
        }
      }
    },
  });

  // 面板内容要用的应用数据（`panes/deps.ts`）。
  const paneDeps: PaneDeps = {
    staff: {
      // 只取着员工页那一个员工的详情；名字对不上（刚换员工、请求还没发）就是加载中。
      detailOf: (name) =>
        name === staffName
          ? { detail: detail.data, error: detail.error, loading: detail.loading }
          : { detail: null, error: null, loading: true },
      meta: meta.data,
      lint: lint.data ?? [],
      staffNames: (staff.data ?? []).map((entry) => entry.name),
      tab,
      onTab: setTab,
      onOpenStaff: select,
      onDelete: (name) => setDeleteTarget(name),
      onReload: reloadStaff,
    },
    flow: {
      onOpenTerminal: openTerminal,
      onOpenProfile: select,
      onEnded: endedTerminal,
      ending: optimisticEnds.ending,
      onFlowShown: optimisticEnds.flowShown,
    },
    term: { label: terminalLabel, uiTheme: theme },
    settings: { theme, onTheme: chooseTheme, onBack: leaveSettings },
  };

  return (
    <ToastContext.Provider value={notify}>
      <div
        className={asideOpen ? "app" : "app aside-hidden"}
        style={{ "--aside-w": `${asideWidth}px` } as CSSProperties}
      >
        {/* 左栏占满左侧整个高度（用户 2026-11-30，像 herdr app）：顶部是收起按钮和应用名，
            顶栏只在右侧主区上方。收起时面板仍挂着（只是 hidden），在岗树的展开状态不丢。 */}
        <aside id="aside" hidden={!asideOpen}>
          {asideOpen ? <AsideHead onCollapse={toggleAside} /> : null}
          <div className="aside-body">
            <Aside
              instances={instances}
              error={instancesError}
              staffNames={staffNames}
              staffTitles={staffTitles}
              selected={selected}
              staff={staff.data}
              visible={visible}
              lint={lint.data ?? []}
              onTerminal={openTerminal}
              onOpenProfile={select}
              onEdit={editStaff}
              onDelete={setDeleteTarget}
              order={staffOrder}
              onMove={moveStaffOrder}
              onEnded={endedTerminal}
              ending={optimisticEnds.ending}
            />
          </div>
        </aside>
        {asideOpen ? <AsideHandle width={asideWidth} onWidth={setAsideWidth} /> : null}
        <div className="main-col">
          <Topbar
            asideOpen={asideOpen}
            onShowAside={toggleAside}
            settingsActive={route.kind === "settings"}
            onSettings={openSettings}
            search={search}
            onSearch={setSearch}
            onHire={() => setHireOpen(true)}
            flowActive={route.kind === "flow"}
            onFlow={openFlow}
            lintBadge={lintBadge}
            onLint={() => setLintOpen(true)}
            onHelp={() => setHelpOpen(true)}
          />
          {staff.error !== null ? (
            <div className="banner">
              {t("Failed to load staff: ")}
              <FailureInline failure={staff.error} />
            </div>
          ) : null}
          <main id="main">
            <PaneDepsContext.Provider value={paneDeps}>
              <WorkspaceView
                ws={ws}
                empty={<div className="empty muted">{t("Select a staff member on the left.")}</div>}
                onOpen={(intent) => go(routeOf(intent.content))}
                onClose={() => go({ kind: "empty" })}
              />
            </PaneDepsContext.Provider>
          </main>
        </div>
      </div>
      <ToastHost message={toast} onClose={closeToast} />
      {helpOpen ? <HelpDialog onClose={() => setHelpOpen(false)} /> : null}
      {hireOpen ? (
        <HireDialog
          agents={meta.data?.agents ?? ["pi", "claude", "codex"]}
          meta={meta.data}
          staff={staff.data ?? []}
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
            // DeleteDialog 提交前已经问过「放弃未保存的修改」，这里直接跳转。
            // 再走 select() 会问第二遍，第二次取消还会停在已删除员工的白页上。
            // 删掉的正是当前打开的：主区域回到空状态，从左侧再选一个（用户 2026-11-30）。
            if (selected === name) go({ kind: "empty" });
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
    </ToastContext.Provider>
  );
}
