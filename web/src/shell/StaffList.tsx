// 左栏下半：员工列表（`#staff .row[data-name]` 是 verify-crew 的稳定句柄）。
//
// 搜索框在顶栏，过滤逻辑放在 App 里，这里只渲染结果。
//
// 顺序：拖动一行、或按 Alt+↑/↓，都会把新顺序写回 cookie（`rowOrder.ts`），刷新后还在。
// 右键一行弹自己的菜单（用户 2026-11-30）：编辑档案、删除（删除等 #245 的接口，先禁用）。

import { type KeyboardEvent } from "react";
import { ChevronDown, ChevronRight, TriangleExclamationPoint, UserPlus } from "lucide-react";
import type { LintFinding, StaffSummary } from "../api/types";
import { useT } from "../i18n/I18nProvider";
import { useCollapsed } from "./collapse";
import { type MenuRequest } from "../widgets/ContextMenu";
import { Hint } from "../widgets/Tooltip.tsx";
import { arrange } from "./rowOrder";
import { useToast } from "./Toast";
import { useRowDrag } from "./useRowDrag";

/** 员工栏整栏折叠（与在岗栏一样存 localStorage，各用各的 key）。 */
const COLLAPSE_KEY = "crew-staff-collapsed";
/** 拖动分组：员工栏只有一个组（拖放时只和自己这一组比较）。 */
const DRAG_GROUP = "staff";

export interface StaffListProps {
  staff: StaffSummary[] | null;
  visible: StaffSummary[];
  /** 当前标签页是员工页时，那个员工（`.sel`）。 */
  selected: string | null;
  /** 每个员工自己的 lint 问题（行尾画警告图标）。 */
  lint: LintFinding[];
  onSelect: (name: string) => void;
  /** 右键「编辑档案」：选中这个员工并切到档案标签。 */
  onEdit: (name: string) => void;
  /** 右键「删除…」：弹删除确认弹层（`DeleteDialog`，员工页的「删除…」用同一个）。 */
  onDelete: (name: string) => void;
  /** 一个员工都没有时的「新建 Commander」（用户 2026-12-03）。 */
  onCreateCommander: () => void;
  /** 「招聘…」：打开招聘弹层（用户 2026-12-09 从顶栏挪到这一节的标题行右端）。 */
  onHire: () => void;
  creatingCommander: boolean;
  /** 记下的顺序（整列表，含被搜索过滤掉的名字）。 */
  order: string[];
  onMove: (moving: string, target: string, after: boolean) => void;
  onMenu: (menu: MenuRequest) => void;
}

/** 员工的 lint 问题：路径形如 `staff/<name>/profile.toml`。 */
export function lintFor(lint: LintFinding[], name: string): LintFinding[] {
  return lint.filter((finding) => finding.path.startsWith(`staff/${name}/`));
}

export function StaffList({
  staff,
  visible,
  selected,
  lint,
  onSelect,
  onEdit,
  onDelete,
  onCreateCommander,
  onHire,
  creatingCommander,
  order,
  onMove,
  onMenu,
}: StaffListProps) {
  const t = useT();
  const notify = useToast();
  const [collapsed, toggle] = useCollapsed(COLLAPSE_KEY);
  const open = !collapsed.has("sec");

  const byName = new Map((staff ?? []).map((entry) => [entry.name, entry]));
  const allNames = [...byName.keys()];
  const shown = new Set(visible.map((entry) => entry.name));
  // 顺序按整列表算（cookie 里是所有名字），显示时只留下搜索命中的那些。
  const ordered = arrange(order, allNames).filter((name) => shown.has(name));
  const drag = useRowDrag((_group, _present, moving, target, after) => onMove(moving, target, after));

  const onRowKeyDown = (event: KeyboardEvent<HTMLElement>, name: string) => {
    if (event.altKey && (event.key === "ArrowUp" || event.key === "ArrowDown")) {
      event.preventDefault();
      event.stopPropagation();
      const at = ordered.indexOf(name);
      const next = ordered[at + (event.key === "ArrowUp" ? -1 : 1)];
      if (at < 0 || next === undefined) return;
      onMove(name, next, event.key === "ArrowDown");
      notify({
        text: t("Moved {name} to position {n}", { name, n: at + (event.key === "ArrowDown" ? 2 : 0) }),
      });
      return;
    }
    // 行本身可聚焦，回车 / 空格等于点一下（WCAG 2.1.1：Tab 到行上要能打开它）。这不是
    // `j` / `k` 的键盘导航（2026-12-03 已删）：只在行拿到焦点时生效，与在岗实例行一致。
    if (event.key === "Enter" || event.key === " ") {
      event.preventDefault();
      onSelect(name);
    }
  };

  const rows = ordered.flatMap((name) => {
    const entry = byName.get(name);
    if (entry === undefined) return [];
    const own = lintFor(lint, name);
    return [
      <div
        key={entry.name}
        className={
          "row staff" +
          (entry.name === selected ? " sel" : "") +
          (drag.dragging === entry.name ? " dragging" : "") +
          (drag.drop === null || drag.drop.key !== entry.name
            ? ""
            : drag.drop.after
              ? " drop-after"
              : " drop-before")
        }
        data-name={entry.name}
        tabIndex={0}
        aria-keyshortcuts="Alt+ArrowUp Alt+ArrowDown"
        onClick={() => onSelect(entry.name)}
        onContextMenu={(event) => {
          event.preventDefault();
          event.stopPropagation();
          onMenu({
            x: event.clientX,
            y: event.clientY,
            label: t("Actions for {name}", { name: entry.name }),
            items: [
              { id: "edit", label: "Edit profile", onSelect: () => onEdit(entry.name) },
              {
                id: "delete",
                label: "Delete…",
                danger: true,
                onSelect: () => onDelete(entry.name),
              },
            ],
          });
        }}
        onKeyDown={(event) => onRowKeyDown(event, entry.name)}
        {...drag.row(entry.name, DRAG_GROUP, allNames)}
      >
        {/* 空的箭头列：员工没有子行，但名字和在岗实例的状态列对齐（树的第 0 层）。 */}
        <span className="twisty" />
        {/* 左边 title、右边员工名（用户 2026-12-08）；没有 title 时左边就是员工名，右边留空。 */}
        {entry.title ? <span className="name">{entry.title}</span> : <span className="mono name">{entry.name}</span>}
        <span className="r faint mono">{entry.title ? entry.name : ""}</span>
        {own.length > 0 ? (
          <Hint label={t(["{n} lint problem", "{n} lint problems"], { n: own.length })}>
            <span className="st b" role="img" aria-label={t(["{n} lint problem", "{n} lint problems"], { n: own.length })}>
              <TriangleExclamationPoint size={11} aria-hidden="true" />
            </span>
          </Hint>
        ) : null}
      </div>,
    ];
  });

  return (
    <>
      <div className="sec" id="staff-head">
        <Hint label={open ? t("Collapse list") : t("Expand list")}>
          <button
            type="button"
            className="twisty"
            aria-expanded={open}
            aria-label={open ? t("Collapse list") : t("Expand list")}
            onClick={() => toggle("sec")}
          >
            {open ? <ChevronDown size={12} aria-hidden="true" /> : <ChevronRight size={12} aria-hidden="true" />}
          </button>
        </Hint>
        {t("Staff profiles ({n})", { n: visible.length })}
        {/* 节标题行的动作按钮（照 VS Code 视图标题栏的动作）：靠右，节收起时也在。`#hire` 是 verify-crew 的句柄。 */}
        <Hint label={t("Hire a staff member…")}>
          <button id="hire" type="button" className="icon-btn sec-act" aria-label={t("Hire a staff member…")} onClick={onHire}>
            <UserPlus size={14} aria-hidden="true" />
          </button>
        </Hint>
      </div>
      <div id="staff" hidden={!open}>
        {staff !== null && staff.length === 0 ? (
          <div className="note staff-empty">
            <p>{t("No staff yet. Create a Commander?")}</p>
            <button
              type="button"
              className="btn"
              id="create-commander"
              disabled={creatingCommander}
              onClick={onCreateCommander}
            >
              {creatingCommander ? t("Creating…") : t("Create Commander")}
            </button>
          </div>
        ) : null}
        {rows}
      </div>
    </>
  );
}
