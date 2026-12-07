// 员工详情：头部（标题、meta、lint 警告条）、标签页、标签内容。
//
// 每个员工一个员工页（交互模型 v2 O2），都常驻：详情、档案 / 记忆 / 日志 / 高级的小标签都由这一页自己持有
// （`App` 不再只拉一个详情）；看不见的员工页不接 Ctrl+S、不挂 `#save-btn` 这类句柄（`visible`）。
//
// 四个标签：档案（`widgets/DocPane`）、记忆与日志（直接调 `/api/*`）、高级（编辑 profile.toml）。
// 档案编辑面板一直挂着、用 hidden 切换（旧网页的行为）：切标签不卸载编辑器，
// 也不要求放弃未保存的修改。未保存检查只在切员工、删除员工、切页面时做
// （`widgets/dirty` 的 confirmDiscard，弹应用内确认框）；关窗口不拦（用户 2026-11-30：不要浏览器原生框）。

import * as Tabs from "@radix-ui/react-tabs";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { api } from "../api/endpoints";
import type { LintFinding, Meta, StaffDetail } from "../api/types";
import { useAsync } from "../hooks";
import { useT } from "../i18n/I18nProvider";
import type { Msg } from "../i18n/core";
import { LintWarn } from "../shell/LintWarn";
import { lintFor } from "../shell/StaffList";
import { LogTab } from "./LogTab";
import { MemoryTab } from "./MemoryTab";
import { ProfileTab } from "./ProfileTab";
import { AdvancedTab } from "./AdvancedTab";
import { FailureText } from "../widgets/Failure";

export type Tab = "profile" | "memory" | "log" | "advanced";

const TABS: { key: Tab; labelKey: Msg }[] = [
  { key: "profile", labelKey: "Profile" },
  { key: "memory", labelKey: "Memory" },
  { key: "log", labelKey: "Log" },
  { key: "advanced", labelKey: "Advanced" },
];

/** 「编辑档案」之类：要求某个员工页切到某个小标签；`seq` 变了才算一次新要求。 */
export interface TabRequest {
  name: string;
  tab: Tab;
  seq: number;
}

export interface StaffPageProps {
  /** 这一页是哪个员工（内容 `{kind: "staff", name}` 给的，架构评审 W3）。 */
  name: string;
  /** 这一页是当前标签页：看不见的员工页不接 Ctrl+S、不挂 `#save-btn` 这类句柄。 */
  visible: boolean;
  meta: Meta | null;
  lint: LintFinding[];
  tabRequest: TabRequest | null;
  onOpenStaff: (name: string) => void;
  /** 「删除…」：打开删除确认弹层。 */
  onDelete: () => void;
  /** 「重命名…」：打开改名弹层（改员工名 `name`，不是 title；PLAN §4.28）。 */
  onRename: () => void;
  /** 这一页里的写操作成功之后，重取员工列表与 lint（这一页的详情自己重取）。 */
  onReload: () => void;
  /**
   * 这一页第一次画得出完整内容（详情和档案都载入了，或载入失败有了错误）时调一次：预览标签换员工时，
   * 新的一页先藏着加载，到这时才换掉旧的（`panes/staff.tsx`），中间不出现「载入中」。
   */
  onReady?: (() => void) | undefined;
}

export function StaffPage(props: StaffPageProps) {
  const t = useT();
  const { name, tabRequest, onReload } = props;
  const [tab, setTab] = useState<Tab>("profile");
  const load = useMemo(() => (signal: AbortSignal) => api.staff.get(name, signal), [name]);
  const loaded = useAsync<StaffDetail>(load, `staff:${name}`);
  const reloadDetail = loaded.reload;
  const reload = useCallback(() => {
    reloadDetail();
    onReload();
  }, [reloadDetail, onReload]);
  // 「编辑档案」：只认给这个员工的、新的那一次要求。
  useEffect(() => {
    if (tabRequest !== null && tabRequest.name === name) setTab(tabRequest.tab);
  }, [tabRequest?.seq]);

  const detail = loaded.data;
  const [docReady, setDocReady] = useState(false);
  const markDocReady = useCallback(() => setDocReady(true), []);
  const ready = loaded.error !== null || (detail !== null && docReady);
  const onReadyRef = useRef(props.onReady);
  onReadyRef.current = props.onReady;
  useEffect(() => {
    if (ready) onReadyRef.current?.();
  }, [ready]);
  if (detail === null) {
    if (loaded.error !== null) {
      return (
        <div className="body">
          <FailureText failure={loaded.error} />
        </div>
      );
    }
    return <div className="empty muted">{t("Loading…")}</div>;
  }

  const own = lintFor(props.lint, detail.name);
  const meta = [
    <span key="agent" className="mono muted">
      {detail.agent}
    </span>,
    detail.model ? (
      <span key="model" className="mono muted">
        {detail.model}
      </span>
    ) : null,
    detail.skills.length > 0 ? (
      <span key="skills" className="muted">
        skill <span className="mono">{detail.skills.join(", ")}</span>
      </span>
    ) : null,
    detail.mcp.length > 0 ? (
      <span key="mcp" className="muted">
        mcp <span className="mono">{detail.mcp.join(", ")}</span>
      </span>
    ) : null,
    <span key="scope" className="muted">
      scope <span className="mono">{detail.scope}</span>
    </span>,
    <span key="memory" className="muted">
      {t(["{n} memory entry", "{n} memory entries"], { n: detail.memory_entries })}
      {t([" / {n} character", " / {n} characters"], { n: detail.memory_chars })}
    </span>,
  ];

  return (
    <Tabs.Root
      className="staff-page"
      value={tab}
      onValueChange={(value) => setTab(value as Tab)}
      // 手动激活：焦点落到标签上不切页，和原来一样要按一下（`activationMode` 只影响键盘）。
      activationMode="manual"
    >
      <div className="head">
        <div className="title-row">
          <h1>{`${detail.name} · ${detail.title}`}</h1>
          <div className="actions">
            <button type="button" className="btn" onClick={props.onRename}>
              {t("Rename…")}
            </button>
            <button type="button" className="btn danger" onClick={props.onDelete}>
              {t("Delete…")}
            </button>
          </div>
        </div>
        <div className="meta">{meta}</div>
        {loaded.error !== null ? <FailureText failure={loaded.error} /> : null}
        <LintWarn findings={own} />
        <Tabs.List className="tabs">
          {TABS.map((item) => (
            <Tabs.Trigger key={item.key} value={item.key} className="tab">
              {t(item.labelKey)}
            </Tabs.Trigger>
          ))}
        </Tabs.List>
      </div>
      {/* 编辑面板常驻（`forceMount`），`hidden` 只切换可见性：切标签后缓冲区、焦点与撤销栈都还在。
          「整页就是文档」：面板要撑满标签页剩余高度（.body.doc-body 的 flex 链）。 */}
      <Tabs.Content
        value="profile"
        forceMount
        tabIndex={-1}
        className="body doc-body"
        hidden={tab !== "profile"}
      >
        <ProfileTab
          name={detail.name}
          limit={props.meta?.limits.profile_md_chars ?? null}
          onChanged={reload}
          active={props.visible && tab === "profile"}
          onReady={markDocReady}
        />
      </Tabs.Content>
      {/* profile.toml 的表单同样常驻：切到记忆再切回来，填了一半的内容还在。 */}
      <Tabs.Content value="advanced" forceMount tabIndex={-1} className="body" hidden={tab !== "advanced"}>
        <AdvancedTab
          name={detail.name}
          agents={props.meta?.agents ?? ["pi", "claude", "codex"]}
          onChanged={reload}
          active={props.visible && tab === "advanced"}
        />
      </Tabs.Content>
      {/* 记忆与日志不常驻（不加 `forceMount`）：没选中时 Radix 本来就不挂载，和原来按需挂载一样，
          省掉一次 `/api/mem` / `/api/log`；选中时它们才有 `role="tabpanel"` 与 `aria-labelledby`，
          标签的 `aria-controls` 才指得到东西（2026-12-07 评审 I3）。四个面板都 `tabIndex={-1}`，
          从标签按 Tab 直接进面板里的控件，不先停在整个面板上（复核 N5）。 */}
      <Tabs.Content value="memory" className="body" tabIndex={-1}>
        <MemoryTab name={detail.name} meta={props.meta} onChanged={reload} />
      </Tabs.Content>
      <Tabs.Content value="log" className="body" tabIndex={-1}>
        <LogTab name={detail.name} onChanged={reload} />
      </Tabs.Content>
    </Tabs.Root>
  );
}
