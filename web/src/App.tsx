// 应用外壳：顶栏 + 左栏 + 主区域 + toast + 弹层（PLAN §4.14）。
//
// 页面之间不引路由库：主区域显示什么放在 location.hash 里（`#staff/<name>`、`#skills`），
// 刷新和后退都还成立。每个页面自己的状态留在页面组件里。

import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { api } from "./api/endpoints";
import { explain } from "./api/client";
import type {
  Doc,
  Instances,
  LintFinding,
  Meta,
  SkillsReport,
  StaffDetail,
  StaffSummary,
} from "./api/types";
import { useAsync, useInterval, useRoute } from "./hooks";
import { ToastContext, ToastHost, type ToastMessage } from "./shell/Toast";
import { Topbar } from "./shell/Topbar";
import { InstancesPane } from "./shell/Instances";
import { StaffList } from "./shell/StaffList";
import { HelpDialog } from "./shell/HelpDialog";
import { useTheme } from "./shell/theme";
import { StaffPage, type Tab } from "./pages/StaffPage";
import { SkillsPage } from "./pages/SkillsPage";
import { HireDialog } from "./pages/HireDialog";
import { ArchiveDialog } from "./pages/ArchiveDialog";
import { ProfileEditDialog } from "./pages/ProfileEditDialog";
import { LintDialog } from "./pages/LintDialog";
import { confirmDiscard } from "./widgets/dirty";
import { hasDocSaver, saveDoc } from "./widgets/docSave";

/** `/api/instances` 的轮询间隔（PLAN §4.6）。 */
const INSTANCES_MS = 3000;

export function App() {
  const [route, go] = useRoute();
  const [theme, toggleTheme] = useTheme();
  const [search, setSearch] = useState("");
  const [tab, setTab] = useState<Tab>("profile");
  const [toast, setToast] = useState<ToastMessage | null>(null);
  const [helpOpen, setHelpOpen] = useState(false);
  const [hireOpen, setHireOpen] = useState(false);
  const [lintOpen, setLintOpen] = useState(false);
  const [editOpen, setEditOpen] = useState(false);
  const [archiveOpen, setArchiveOpen] = useState(false);

  const notify = useCallback((message: ToastMessage) => setToast(message), []);
  const closeToast = useCallback(() => setToast(null), []);

  const meta = useAsync<Meta>((signal) => api.meta(signal), "meta");
  const staff = useAsync<StaffSummary[]>((signal) => api.staff.list(signal), "staff");
  const lint = useAsync<LintFinding[]>((signal) => api.lint(signal), "lint");
  // 启动取一次 Skill 状态（顶栏圆点要用）；每次打开 Skill 页再取一次。
  const skills = useAsync<SkillsReport>((signal) => api.skills.status(signal), "skills");

  // 在岗实例每 3 秒刷新；失败时保留上一次的数据、只显示错误，下一次成功就把树画回来
  // （Instances 在 error 非空时暂时不画实例树，旧网页也是这样）。
  const [instances, setInstances] = useState<Instances | null>(null);
  const [instancesError, setInstancesError] = useState<string | null>(null);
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
          const { message, hint } = explain(err);
          setInstancesError(hint ? `${message}（提示：${hint}）` : message);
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

  const loadDetail = useMemo(
    () => (selected === null ? null : (signal: AbortSignal) => api.staff.get(selected, signal)),
    [selected],
  );
  const detail = useAsync<StaffDetail>(loadDetail, `staff:${selected ?? ""}`);
  // 换了员工，标签回到档案。只跟选中的名字：数据到达时不要再重置一次，
  // 否则用户在加载期间点过的标签会被第二次重置掉（评审 S1）。
  useEffect(() => setTab("profile"), [selected]);

  const loadProfile = useMemo(
    () => (selected === null ? null : (signal: AbortSignal) => api.docs.profile(selected, signal)),
    [selected],
  );
  const profile = useAsync<Doc>(loadProfile, `profile:${selected ?? ""}`);

  // 详情页里的写操作（保存交接、编辑 profile、归档）之后：重取详情、员工列表与 lint。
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
      // Skill 页既没有员工列表也没有文档：旧网页在这一页让出全部快捷键（j / k 不跳员工）。
      if (route.kind === "skills") return;
      const mod = event.ctrlKey || event.metaKey;
      const docTab = tab === "profile" || tab === "handoff";
      // Ctrl/⌘+S 是全局的：焦点在员工列表或搜索框里也保存当前文档（旧版行为）。
      if (mod && !event.altKey && (event.key === "s" || event.key === "S") && docTab && hasDocSaver(tab)) {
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
  }, [route.kind, selected, select, tab, visible]);

  // 顶栏 Skill 按钮：已经在 Skill 页时重新载入一次状态；离开之前照常检查未保存的编辑。
  const openSkills = () => {
    void confirmDiscard().then((ok) => {
      if (!ok) return;
      if (route.kind === "skills") skills.reload();
      else go({ kind: "skills" });
    });
  };
  // 有可升级的目录时圆点亮（状态全部来自 /api/skills，不自己判断）。
  const skillsDot =
    skills.data?.skills.some((skill) => skill.targets.some((target) => target.status === "outdated")) ?? false;

  return (
    <ToastContext.Provider value={notify}>
      <Topbar
        search={search}
        onSearch={setSearch}
        onSkills={openSkills}
        skillsDot={skillsDot}
        onHire={() => setHireOpen(true)}
        lintBadge={lintBadge}
        onLint={() => setLintOpen(true)}
        onHelp={() => setHelpOpen(true)}
        theme={theme}
        onToggleTheme={toggleTheme}
      />
      {staff.error !== null ? <div className="banner">{`读取员工失败：${staff.error}`}</div> : null}
      <div className="app">
        <aside>
          <InstancesPane
            instances={instances}
            error={instancesError}
            staffNames={(staff.data ?? []).map((entry) => entry.name)}
            selected={selected}
            onSelect={select}
          />
          <StaffList
            staff={staff.data}
            visible={visible}
            selected={selected}
            lint={lint.data ?? []}
            onSelect={select}
          />
        </aside>
        <main id="main">
          {route.kind === "skills" ? (
            <SkillsPage
              report={skills.data}
              error={skills.error}
              loading={skills.loading}
              onReload={skills.reload}
              onApplied={(next) => skills.set({ data: next })}
            />
          ) : route.kind === "staff" ? (
            <StaffPage
              detail={detail.data}
              error={detail.error}
              loading={detail.loading}
              profile={profile.data}
              profileError={profile.error}
              meta={meta.data}
              lint={lint.data ?? []}
              tab={tab}
              onTab={setTab}
              onOpenStaff={select}
              onEditProfile={() => setEditOpen(true)}
              onArchive={() => setArchiveOpen(true)}
              onReload={reloadStaff}
            />
          ) : (
            <div className="empty muted">从左侧选一个员工。</div>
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
      {editOpen && selected !== null ? (
        <ProfileEditDialog
          name={selected}
          staffNames={(staff.data ?? []).map((entry) => entry.name)}
          onClose={() => setEditOpen(false)}
          onChanged={reloadStaff}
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
            if (next === undefined) go({ kind: "empty" });
            else select(next.name);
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
