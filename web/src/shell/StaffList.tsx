// 左栏下半：员工列表（`#staff .row[data-name]` 是 verify-crew 的稳定句柄）。
//
// 搜索框在顶栏，过滤逻辑放在 App 里，这里只渲染结果。

import type { LintFinding, StaffSummary } from "../api/types";
import { useT } from "../i18n/I18nProvider";
import { useCollapsed } from "./collapse";

/** 员工栏整栏折叠（与在岗栏一样存 localStorage，各用各的 key）。 */
const COLLAPSE_KEY = "crew-staff-collapsed";

export interface StaffListProps {
  staff: StaffSummary[] | null;
  visible: StaffSummary[];
  selected: string | null;
  /** 每个员工自己的 lint 问题（用于行尾的 ▲）。 */
  lint: LintFinding[];
  onSelect: (name: string) => void;
}

/** 员工的 lint 问题：路径形如 `staff/<name>/profile.toml`。 */
export function lintFor(lint: LintFinding[], name: string): LintFinding[] {
  return lint.filter((finding) => finding.path.startsWith(`staff/${name}/`));
}

export function StaffList({ staff, visible, selected, lint, onSelect }: StaffListProps) {
  const t = useT();
  const [collapsed, toggle] = useCollapsed(COLLAPSE_KEY);
  const open = !collapsed.has("sec");
  const rows = visible.map((entry) => {
    const own = lintFor(lint, entry.name);
    return (
      <div
        key={entry.name}
        className={"row staff" + (entry.name === selected ? " sel" : "")}
        data-name={entry.name}
        onClick={() => onSelect(entry.name)}
      >
        {/* 空的箭头列：员工没有子行，但名字和在岗实例的状态列对齐（树的第 0 层）。 */}
        <span className="twisty" />
        <span className="mono name">{entry.name}</span>
        <span className="r faint">{entry.title || ""}</span>
        {own.length > 0 ? (
          <span className="st b" title={t(["{n} lint problem", "{n} lint problems"], { n: own.length })}>
            ▲
          </span>
        ) : null}
      </div>
    );
  });

  return (
    <>
      <div className="sec" id="staff-head">
        <button
          type="button"
          className="twisty"
          aria-expanded={open}
          title={open ? t("Collapse list") : t("Expand list")}
          onClick={() => toggle("sec")}
        >
          {open ? "▾" : "▸"}
        </button>
        {t("Staff ({n})", { n: visible.length })}
      </div>
      <div id="staff" hidden={!open}>
        {staff !== null && staff.length === 0 ? (
          <div className="note">{t("This project has no staff available. Click \"＋ Hire\" in the top right to create one.")}</div>
        ) : null}
        {rows}
      </div>
    </>
  );
}
