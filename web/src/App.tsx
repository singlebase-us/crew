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
import { AsideHandle, useAsideWidth } from "./shell/AsideHandle";
import { InstancesPane } from "./shell/Instances";
import { TerminalView } from "./term/TerminalView";
import { shownInstance, spokenName, staffOfInstanceName } from "./naming";
import { StaffList } from "./shell/StaffList";
import { HelpDialog } from "./shell/HelpDialog";
import { FailureInline } from "./widgets/Failure";
import { useTheme } from "./shell/theme";
import { StaffPage, type Tab } from "./pages/StaffPage";
import { FlowPage } from "./pages/FlowPage";
import { HireDialog } from "./pages/HireDialog";
import { ArchiveDialog } from "./pages/ArchiveDialog";
import { SettingsPage } from "./pages/SettingsPage";
import { LintDialog } from "./pages/LintDialog";
import { confirmDiscard } from "./widgets/dirty";
import { hasDocSaver, saveDoc } from "./widgets/docSave";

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
  const [theme, toggleTheme, chooseTheme] = useTheme();
  const [search, setSearch] = useState("");
  const [tab, setTab] = useState<Tab>("profile");
  const [toast, setToast] = useState<ToastMessage | null>(null);
  const [helpOpen, setHelpOpen] = useState(false);
  const [hireOpen, setHireOpen] = useState(false);
  const [lintOpen, setLintOpen] = useState(false);
  const [archiveOpen, setArchiveOpen] = useState(false);
  const [asideOpen, setAsideOpen] = useState<boolean>(storedAsideOpen);
  // 收起再展开时还是拖过的宽度：宽度和折叠分开存。
  const [asideWidth, setAsideWidth] = useAsideWidth();

  const notify = useCallback((message: ToastMessage) => setToast(message), []);
  const closeToast = useCallback(() => setToast(null), []);

  const meta = useAsync<Meta>((signal) => api.meta(signal), "meta");
  const staff = useAsync<StaffSummary[]>((signal) => api.staff.list(signal), "staff");
  const lint = useAsync<LintFinding[]>((signal) => api.lint(signal), "lint");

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
        },
        (err: unknown) => {
          setInstancesError({ err });
        },
      )
      .finally(() => {
        instancesInFlight.current = false;
      });
  }, []);
  useEffect(refreshInstances, [refreshInstances]);
  useInterval(refreshInstances, INSTANCES_MS);

  const selected = route.kind === "staff" ? route.name : null;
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

  // 名字分层（DESIGN 第 24 条）：左栏在岗树和终端页以 title 为主名，地址只进悬浮提示。
  const staffNames = useMemo(() => (staff.data ?? []).map((entry) => entry.name), [staff.data]);
  const staffTitles = useMemo(
    () => new Map((staff.data ?? []).map((entry) => [entry.name, entry.title])),
    [staff.data],
  );
  const terminalLabel = (address: string): string | null => {
    const terminal = instances?.terminals.find((entry) => entry.address === address);
    if (terminal !== undefined) return spokenName(shownInstance(terminal.name, staffNames, staffTitles));
    // 不是 crew 实例、而是某组的上级（通常是 Commander）：和左栏组头一样，名字 · agent · 位置。
    const parent = instances?.tree?.find((group) => group.parent?.address === address)?.parent;
    if (parent === undefined || parent === null) return null;
    return [parent.name ?? t("(unnamed)"), parent.agent, parent.where].filter((part) => part).join(" · ");
  };
  // 终端页顶栏的「档案」：认得出是哪个员工的实例才有。
  const terminalOwner = (address: string): string | null => {
    const terminal = instances?.terminals.find((entry) => entry.address === address);
    return terminal === undefined ? null : staffOfInstanceName(terminal.name, staffNames);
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
  // 终端页里没有编辑器，不用过未保存检查。
  const openTerminalSettings = useCallback(() => go({ kind: "settings", section: "terminal" }), [go]);

  // 从设置页返回时回到刚才那一页：员工或终端（hash 里只有当前页面，所以要自己记一个）。
  const lastPage = useRef<Route | null>(null);
  useEffect(() => {
    if (route.kind === "staff" || route.kind === "term") lastPage.current = route;
  }, [route]);
  const leaveSettings = useCallback(() => {
    go(lastPage.current ?? { kind: "empty" });
  }, [go]);

  const toggleAside = useCallback(() => {
    setAsideOpen((open) => {
      try {
        localStorage.setItem(ASIDE_KEY, open ? "1" : "0");
      } catch {
        // 隐私模式：不记住，不影响这次折叠。
      }
      return !open;
    });
  }, []);

  const loadDetail = useMemo(
    () => (selected === null ? null : (signal: AbortSignal) => api.staff.get(selected, signal)),
    [selected],
  );
  const detail = useAsync<StaffDetail>(loadDetail, `staff:${selected ?? ""}`);
  // 换了员工，标签回到档案。只跟选中的名字：数据到达时不要再重置一次，
  // 否则用户在加载期间点过的标签会被第二次重置掉（评审 S1）。
  useEffect(() => setTab("profile"), [selected]);

  // 详情页里的写操作（保存档案、编辑 profile、归档）之后：重取详情、员工列表与 lint。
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

  // 全局快捷键（PLAN §4.6）：弹层打开时全让给弹层。
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (document.querySelector("dialog[open]") !== null) return;
      const mod = event.ctrlKey || event.metaKey;
      const docTab = tab === "profile";
      // Ctrl/⌘+S 是全局的：焦点在员工列表或搜索框里也保存当前文档（旧版行为）。
      // 编辑器自己处理过的 Ctrl/⌘+S 已经 preventDefault，不要再存一遍。
      if (
        mod &&
        !event.altKey &&
        !event.defaultPrevented &&
        (event.key === "s" || event.key === "S") &&
        docTab &&
        hasDocSaver(tab)
      ) {
        event.preventDefault();
        saveDoc(tab);
        return;
      }
      if (mod || event.altKey) return;
      const target = event.target;
      if (target instanceof HTMLElement && target.isContentEditable) return;
      if (
        target instanceof HTMLInputElement ||
        target instanceof HTMLTextAreaElement ||
        target instanceof HTMLSelectElement
      ) {
        if (target.id === "search") {
          // 搜索框里的 Enter 直接进第一个可见员工并让出焦点，这样 j / k 立刻可用。
          if (event.key === "Escape") target.blur();
          else if (event.key === "Enter") {
            const first = visible[0];
            if (first !== undefined) {
              select(first.name);
              target.blur();
            }
          }
        }
        return;
      }
      if (event.key === "/") {
        event.preventDefault();
        document.getElementById("search")?.focus();
      } else if (event.key === "?") {
        setHelpOpen(true);
      } else if (event.key === "j" || event.key === "k") {
        if (visible.length === 0) return;
        const at = visible.findIndex((entry) => entry.name === selected);
        const step = event.key === "j" ? 1 : -1;
        // 没有选中时 j 从第一个开始、k 从最后一个开始；选中后到哪一头就停在哪一头。
        const next =
          at < 0
            ? visible[step > 0 ? 0 : visible.length - 1]
            : visible[Math.min(Math.max(at + step, 0), visible.length - 1)];
        if (next !== undefined) select(next.name);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [selected, select, tab, visible]);

  return (
    <ToastContext.Provider value={notify}>
      <Topbar
        asideOpen={asideOpen}
        onToggleAside={toggleAside}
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
        theme={theme}
        onToggleTheme={toggleTheme}
      />
      {staff.error !== null ? (
        <div className="banner">
          {t("Failed to load staff: ")}
          <FailureInline failure={staff.error} />
        </div>
      ) : null}
      <div
        className={asideOpen ? "app" : "app aside-hidden"}
        style={{ "--aside-w": `${asideWidth}px` } as CSSProperties}
      >
        <aside id="aside" hidden={!asideOpen}>
          <InstancesPane
            instances={instances}
            error={instancesError}
            staffNames={staffNames}
            staffTitles={staffTitles}
            selected={selected}
            onSelect={select}
            onTerminal={openTerminal}
          />
          <StaffList
            staff={staff.data}
            visible={visible}
            selected={selected}
            lint={lint.data ?? []}
            onSelect={select}
          />
        </aside>
        {asideOpen ? <AsideHandle width={asideWidth} onWidth={setAsideWidth} /> : null}
        <main id="main">
          {route.kind === "staff" ? (
            <StaffPage
              detail={detail.data}
              error={detail.error}
              loading={detail.loading}
              meta={meta.data}
              lint={lint.data ?? []}
              staffNames={(staff.data ?? []).map((entry) => entry.name)}
              tab={tab}
              onTab={setTab}
              onOpenStaff={select}
              onArchive={() => setArchiveOpen(true)}
              onReload={reloadStaff}
            />
          ) : route.kind === "flow" ? (
            <FlowPage onOpenTerminal={openTerminal} />
          ) : route.kind === "term" ? (
            <TerminalView
              address={route.address}
              label={terminalLabel(route.address)}
              uiTheme={theme}
              onClose={() => go({ kind: "empty" })}
              onSettings={openTerminalSettings}
              onProfile={(() => {
                const owner = terminalOwner(route.address);
                return owner === null ? null : () => select(owner);
              })()}
            />
          ) : route.kind === "settings" ? (
            <SettingsPage
              theme={theme}
              onTheme={chooseTheme}
              section={route.section ?? null}
              onBack={leaveSettings}
            />
          ) : (
            <div className="empty muted">{t("Select a staff member on the left.")}</div>
          )}
        </main>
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
      {archiveOpen && selected !== null ? (
        <ArchiveDialog
          name={selected}
          onClose={() => setArchiveOpen(false)}
          onArchived={() => {
            setArchiveOpen(false);
            staff.reload();
            lint.reload();
            const next = (staff.data ?? []).find((entry) => entry.name !== selected);
            // ArchiveDialog 提交前已经问过「放弃未保存的修改」，这里直接跳转。
            // 再走 select() 会问第二遍，第二次取消还会停在已归档员工的白页上。
            if (next === undefined) go({ kind: "empty" });
            else go({ kind: "staff", name: next.name });
          }}
        />
      ) : null}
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
    </ToastContext.Provider>
  );
}
