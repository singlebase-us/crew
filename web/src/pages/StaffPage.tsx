// 员工详情：头部（标题、meta、lint 警告条）、标签页、标签内容。
//
// 四个标签各自取数据（档案/交接共用 `widgets/DocPane`，记忆与日志直接调 `/api/*`）。
// 切标签会卸载编辑器，所以有未保存修改时先问一句（`widgets/dirty`）。

import type { ReactNode } from "react";
import type { LintFinding, Meta, StaffDetail } from "../api/types";
import { LintWarn } from "../shell/LintWarn";
import { lintFor } from "../shell/StaffList";
import { confirmDiscard } from "../widgets/dirty";
import { HandoffTab } from "./HandoffTab";
import { LogTab } from "./LogTab";
import { MemoryTab } from "./MemoryTab";
import { ProfileTab } from "./ProfileTab";

export type Tab = "profile" | "memory" | "log" | "handoff";

const TABS: { key: Tab; label: string }[] = [
  { key: "profile", label: "档案" },
  { key: "memory", label: "记忆" },
  { key: "log", label: "日志" },
  { key: "handoff", label: "交接" },
];

export interface StaffPageProps {
  detail: StaffDetail | null;
  error: string | null;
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
  const { detail } = props;
  if (detail === null) {
    if (props.error !== null) {
      return (
        <div className="body">
          <p>{props.error}</p>
        </div>
      );
    }
    return <div className="empty muted">{props.loading ? "加载中…" : "从左侧选一个员工。"}</div>;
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
        评审线{" "}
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
      {`记忆 ${detail.memory_entries} 条 / ${detail.memory_chars} 字`}
    </span>,
  ];

  return (
    <>
      <div className="head">
        <div className="title-row">
          <h1>{`${detail.name} · ${detail.title}`}</h1>
          <div className="actions">
            <button type="button" className="btn" onClick={props.onEditProfile}>
              编辑 profile
            </button>
            <button type="button" className="btn danger" onClick={props.onArchive}>
              归档…
            </button>
          </div>
        </div>
        <div className="meta">{meta}</div>
        {props.error !== null ? <p className="finding err">{props.error}</p> : null}
        <LintWarn findings={own} />
        <div className="tabs" role="tablist">
          {TABS.map((tab) => (
            <button
              key={tab.key}
              type="button"
              role="tab"
              className={props.tab === tab.key ? "on" : ""}
              aria-selected={props.tab === tab.key}
              onClick={() => {
                // 切标签会卸载编辑区（未保存的缓冲区只活在组件里），先确认。
                if (tab.key === props.tab) {
                  props.onTab(tab.key);
                  return;
                }
                void confirmDiscard().then((ok) => {
                  if (ok) props.onTab(tab.key);
                });
              }}
            >
              {tab.label}
            </button>
          ))}
        </div>
      </div>
      <div className={props.tab === "profile" ? "body doc-body" : "body"}>{renderTab(props)}</div>
    </>
  );
}

function renderTab(props: StaffPageProps): ReactNode {
  const { detail } = props;
  if (detail === null) return null;
  switch (props.tab) {
    case "profile":
      return (
        <ProfileTab name={detail.name} limit={props.meta?.limits.profile_md_chars ?? null} />
      );
    case "memory":
      return <MemoryTab name={detail.name} meta={props.meta} />;
    case "log":
      return <LogTab name={detail.name} />;
    case "handoff":
      return <HandoffTab detail={detail} meta={props.meta} onChanged={props.onReload} />;
  }
}
