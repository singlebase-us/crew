// 员工详情：头部（标题、meta、lint 警告条）、标签页、标签内容。
//
// 四个标签各自取数据（档案/交接共用 `widgets/DocPane`，记忆与日志直接调 `/api/*`）。
// 档案与交接两个编辑面板一直挂着、用 hidden 切换（旧网页的行为）：切标签不卸载编辑器，
// 也不要求放弃未保存的修改。未保存检查只在切员工、归档、关页面时做
// （`widgets/dirty` 的 confirmDiscard 与 beforeunload）。

import type { Deferred } from "../api/client";
import type { LintFinding, Meta, StaffDetail } from "../api/types";
import { useT } from "../i18n/I18nProvider";
import type { Key } from "../i18n/messages";
import { LintWarn } from "../shell/LintWarn";
import { lintFor } from "../shell/StaffList";
import { HandoffTab } from "./HandoffTab";
import { LogTab } from "./LogTab";
import { MemoryTab } from "./MemoryTab";
import { ProfileTab } from "./ProfileTab";
import { FailureText } from "../widgets/Failure";

export type Tab = "profile" | "memory" | "log" | "handoff";

const TABS: { key: Tab; labelKey: Key }[] = [
  { key: "profile", labelKey: "staff.profile_tab" },
  { key: "memory", labelKey: "staff.memory_tab" },
  { key: "log", labelKey: "staff.log_tab" },
  { key: "handoff", labelKey: "staff.handoff_tab" },
];

export interface StaffPageProps {
  detail: StaffDetail | null;
  error: Deferred | null;
  loading: boolean;
  meta: Meta | null;
  lint: LintFinding[];
  tab: Tab;
  onTab: (tab: Tab) => void;
  onOpenStaff: (name: string) => void;
  /** 「编辑 profile」：打开编辑 profile.toml 的弹层。 */
  onEditProfile: () => void;
  /** 「归档…」：打开归档确认弹层。 */
  onArchive: () => void;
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
        {props.loading ? t("common.loading") : t("staff.pick_staff")}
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
        {t("staff.reviews_to")}{" "}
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
      {t("staff.memory_entries", { n: detail.memory_entries })}
      {t("staff.memory_chars", { n: detail.memory_chars })}
    </span>,
  ];

  return (
    <>
      <div className="head">
        <div className="title-row">
          <h1>{`${detail.name} · ${detail.title}`}</h1>
          <div className="actions">
            <button type="button" className="btn" onClick={props.onEditProfile}>
              {t("staff.edit_profile_btn")}
            </button>
            <button type="button" className="btn danger" onClick={props.onArchive}>
              {t("staff.archive_btn")}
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
      {/* 两个编辑面板常驻，hidden 只切换可见性：切标签后缓冲区、焦点与撤销栈都还在。 */}
      <div className="body doc-body" hidden={props.tab !== "profile"}>
        <ProfileTab
          name={detail.name}
          limit={props.meta?.limits.profile_md_chars ?? null}
          onChanged={props.onReload}
          active={props.tab === "profile"}
        />
      </div>
      {/* 档案与交接都是「整页就是文档」：两个面板都要撑满标签页剩余高度（.body.doc-body 的 flex 链）。 */}
      <div className="body doc-body" hidden={props.tab !== "handoff"}>
        <HandoffTab
          detail={detail}
          meta={props.meta}
          onChanged={props.onReload}
          active={props.tab === "handoff"}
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
