// 员工详情：头部（标题、meta、lint 警告条）、标签页、标签内容。
//
// 四个标签：档案（`widgets/DocPane`）、记忆与日志（直接调 `/api/*`）、高级（编辑 profile.toml）。
// 档案编辑面板一直挂着、用 hidden 切换（旧网页的行为）：切标签不卸载编辑器，
// 也不要求放弃未保存的修改。未保存检查只在切员工、删除员工、切页面时做
// （`widgets/dirty` 的 confirmDiscard，弹应用内确认框）；关窗口不拦（用户 2026-11-30：不要浏览器原生框）。

import type { Deferred } from "../api/client";
import type { LintFinding, Meta, StaffDetail } from "../api/types";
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

export interface StaffPageProps {
  detail: StaffDetail | null;
  error: Deferred | null;
  loading: boolean;
  meta: Meta | null;
  lint: LintFinding[];
  /** 员工名候选（高级标签里 reviews_to 的 datalist）。 */
  staffNames: string[];
  tab: Tab;
  onTab: (tab: Tab) => void;
  onOpenStaff: (name: string) => void;
  /** 「删除…」：打开删除确认弹层。 */
  onDelete: () => void;
  /** 这一页里的写操作成功之后，重取详情、员工列表与 lint。 */
  onReload: () => void;
}

export function StaffPage(props: StaffPageProps) {
  const t = useT();
  const { detail } = props;
  if (detail === null) {
    if (props.error !== null) {
      return (
        <div className="body">
          <FailureText failure={props.error} />
        </div>
      );
    }
    return (
      <div className="empty muted">
        {props.loading ? t("Loading…") : t("Select a staff member on the left.")}
      </div>
    );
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
    detail.reviews_to ? (
      <span key="reviews" className="muted">
        {t("Reviews to")}{" "}
        <a
          className="mono wikilink"
          href={`#staff/${encodeURIComponent(detail.reviews_to)}`}
          onClick={(event) => {
            event.preventDefault();
            props.onOpenStaff(detail.reviews_to ?? "");
          }}
        >
          {detail.reviews_to}
        </a>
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
    <>
      <div className="head">
        <div className="title-row">
          <h1>{`${detail.name} · ${detail.title}`}</h1>
          <div className="actions">
            <button type="button" className="btn danger" onClick={props.onDelete}>
              {t("Delete…")}
            </button>
          </div>
        </div>
        <div className="meta">{meta}</div>
        {props.error !== null ? <FailureText failure={props.error} /> : null}
        <LintWarn findings={own} />
        <div className="tabs" role="tablist">
          {TABS.map((tab) => (
            <button
              key={tab.key}
              type="button"
              role="tab"
              className={props.tab === tab.key ? "on" : ""}
              aria-selected={props.tab === tab.key}
              onClick={() => props.onTab(tab.key)}
            >
              {t(tab.labelKey)}
            </button>
          ))}
        </div>
      </div>
      {/* 编辑面板常驻，hidden 只切换可见性：切标签后缓冲区、焦点与撤销栈都还在。
          「整页就是文档」：面板要撑满标签页剩余高度（.body.doc-body 的 flex 链）。 */}
      <div className="body doc-body" hidden={props.tab !== "profile"}>
        <ProfileTab
          name={detail.name}
          limit={props.meta?.limits.profile_md_chars ?? null}
          onChanged={props.onReload}
          active={props.tab === "profile"}
        />
      </div>
      {/* profile.toml 的表单同样常驻：切到记忆再切回来，填了一半的内容还在。 */}
      <div className="body" hidden={props.tab !== "advanced"}>
        <AdvancedTab
          name={detail.name}
          agents={props.meta?.agents ?? ["pi", "claude", "codex"]}
          staffNames={props.staffNames}
          onChanged={props.onReload}
          active={props.tab === "advanced"}
        />
      </div>
      {props.tab === "memory" ? (
        <div className="body">
          <MemoryTab name={detail.name} meta={props.meta} onChanged={props.onReload} />
        </div>
      ) : null}
      {props.tab === "log" ? (
        <div className="body">
          <LogTab name={detail.name} onChanged={props.onReload} />
        </div>
      ) : null}
    </>
  );
}
