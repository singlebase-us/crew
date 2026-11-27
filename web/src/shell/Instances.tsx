// 左栏上半：在岗实例的父子树（PLAN §4.8）。`/api/instances` 每 3 秒刷新一次。
//
// 折叠状态存在 localStorage（`crew-inst-collapsed`），和原实现一致：刷新页面不丢。

import { useCallback, useState, type CSSProperties, type ReactNode } from "react";
import type { Deferred } from "../api/client";
import type { HcTerminal, InstanceGroup, InstanceNode, Instances } from "../api/types";
import { FailureInline } from "../widgets/Failure";
import { useT } from "../i18n/I18nProvider";

const COLLAPSE_KEY = "crew-inst-collapsed";

const STATUS: Record<string, [string, string]> = {
  working: ["●", "w"],
  idle: ["◐", "i"],
  blocked: ["▲", "b"],
  done: ["✓", "d"],
};

function loadCollapsed(): Set<string> {
  try {
    const raw = localStorage.getItem(COLLAPSE_KEY);
    const parsed: unknown = raw ? JSON.parse(raw) : [];
    return new Set(Array.isArray(parsed) ? parsed.filter((x): x is string => typeof x === "string") : []);
  } catch {
    return new Set();
  }
}

function saveCollapsed(collapsed: Set<string>): void {
  try {
    localStorage.setItem(COLLAPSE_KEY, JSON.stringify([...collapsed]));
  } catch {
    // 隐私模式：折叠状态不记住，不影响功能。
  }
}

function countNodes(nodes: InstanceNode[]): number {
  return nodes.reduce((sum, node) => sum + 1 + countNodes(node.children), 0);
}

/** 实例名默认是 `<员工>-<项目>`；取能匹配上的最长员工名。 */
function staffOfInstance(terminal: HcTerminal, staffNames: string[]): string | null {
  const name = terminal.name ?? "";
  let best: string | null = null;
  for (const candidate of staffNames) {
    if ((name === candidate || name.startsWith(`${candidate}-`)) && (best === null || candidate.length > best.length)) {
      best = candidate;
    }
  }
  return best;
}

export interface InstancesProps {
  instances: Instances | null;
  /** 失败存的是原始错误，渲染时才按当前语言展开。 */
  error: Deferred | null;
  staffNames: string[];
  selected: string | null;
  onSelect: (name: string) => void;
  /** 看这个终端的画面（PLAN §4.23）；非 crew 实例也能看，所以按地址传。 */
  onTerminal: (address: string) => void;
}

export function InstancesPane({ instances, error, staffNames, selected, onSelect, onTerminal }: InstancesProps) {
  const t = useT();
  // 看屏幕的按钮：点行本身仍是「选中员工」，两者互不干扰。
  const screenButton = (address: string) => (
    <button
      type="button"
      className="inst-term"
      title={t("Watch the screen")}
      aria-label={t("Watch the screen")}
      onClick={(event) => {
        event.stopPropagation();
        onTerminal(address);
      }}
    >
      ▤
    </button>
  );
  const [collapsed, setCollapsed] = useState<Set<string>>(loadCollapsed);

  const toggle = useCallback((key: string) => {
    setCollapsed((current) => {
      const next = new Set(current);
      if (next.has(key)) next.delete(key);
      else next.add(key);
      saveCollapsed(next);
      return next;
    });
  }, []);

  const list = instances?.terminals ?? [];
  const byAddress = new Map(list.map((terminal) => [terminal.address, terminal]));
  const tree = instances?.tree;

  const twisty = (key: string) => {
    const open = !collapsed.has(key);
    return (
      <button
        type="button"
        className="twisty"
        aria-expanded={open}
        title={open ? t("Collapse list") : t("Expand list")}
        onClick={(event) => {
          event.stopPropagation();
          toggle(key);
        }}
      >
        {open ? "▾" : "▸"}
      </button>
    );
  };

  const instanceRow = (terminal: HcTerminal, depth: number, lead: ReactNode) => {
    const [glyph, cls] = STATUS[terminal.status ?? ""] ?? ["·", "i"];
    const owner = staffOfInstance(terminal, staffNames);
    const title = [terminal.address, terminal.agent, terminal.cwd].filter(Boolean).join(" · ");
    return (
      <div
        className={"row inst" + (owner !== null && owner === selected ? " sel" : "")}
        title={title}
        style={{ "--depth": depth } as CSSProperties}
        onClick={() => {
          if (owner !== null) onSelect(owner);
        }}
      >
        {lead}
        <span className={`st ${cls}`}>{glyph}</span>
        <span className="mono name">{terminal.name ?? terminal.address ?? "?"}</span>
        {terminal.address ? screenButton(terminal.address) : null}
        <span className={`r st ${cls}`}>{terminal.status ?? terminal.state ?? ""}</span>
      </div>
    );
  };

  const renderNode = (node: InstanceNode, depth: number): ReactNode => {
    const terminal: HcTerminal = byAddress.get(node.address) ?? { address: node.address };
    const key = `n:${node.address}`;
    const open = !collapsed.has(key);
    const lead = node.children.length > 0 ? twisty(key) : <span className="twisty" />;
    return (
      <div key={key}>
        <div
          className={"row inst" + (staffOfInstance(terminal, staffNames) === selected ? " sel" : "")}
          title={[terminal.address, terminal.agent, terminal.cwd].filter(Boolean).join(" · ")}
          style={{ "--depth": depth } as CSSProperties}
          onClick={() => {
            const owner = staffOfInstance(terminal, staffNames);
            if (owner !== null) onSelect(owner);
          }}
        >
          {lead}
          <span className={`st ${(STATUS[terminal.status ?? ""] ?? ["·", "i"])[1]}`}>
            {(STATUS[terminal.status ?? ""] ?? ["·", "i"])[0]}
          </span>
          <span className="mono name">{terminal.name ?? terminal.address ?? "?"}</span>
          <span className={`r st ${(STATUS[terminal.status ?? ""] ?? ["·", "i"])[1]}`}>
            {terminal.status ?? terminal.state ?? ""}
          </span>
          {node.cycle ? (
            <span className="faint" title={t("Parent-child cycle, cut here")}>
              ↺
            </span>
          ) : null}
          {open ? null : <span className="faint kids">{`+${countNodes(node.children)}`}</span>}
          {screenButton(node.address)}
        </div>
        {open ? node.children.map((child) => renderNode(child, depth + 1)) : null}
      </div>
    );
  };

  const groupHeader = (group: InstanceGroup) => {
    const parent = group.parent;
    const key = `g:${parent ? parent.address : "-"}`;
    const open = !collapsed.has(key);
    const gone = parent !== null && parent.present === false;
    const [glyph, cls] = parent ? (STATUS[parent.status ?? ""] ?? [null, null]) : [null, null];
    const label = parent ? (
      <>
        <span className="mono">{parent.address}</span>
        {parent.name ? <span className="mono">{` · ${parent.name}`}</span> : null}
        {parent.agent ? <span className="faint">{` ${parent.agent}`}</span> : null}
        {parent.where ? <span className="faint">{` · ${parent.where}`}</span> : null}
      </>
    ) : (
      <span>{t("No parent terminal")}</span>
    );
    return (
      <div key={key}>
        <div
          className={"row grp" + (gone ? " gone" : "")}
          title={
            parent
              ? gone
                ? t("Parent terminal {address} is gone", { address: parent.address })
                : t("Parent terminal {address} (not a crew instance)", { address: parent.address })
              : t("These instances have no parent terminal")
          }
          onClick={() => toggle(key)}
        >
          {twisty(key)}
          {glyph ? <span className={`st ${cls}`}>{glyph}</span> : null}
          <span className="name">{label}</span>
          {gone ? <span className="faint">{t("Gone")}</span> : null}
          <span className="r faint">{String(countNodes(group.children))}</span>
        </div>
        {open ? group.children.map((node) => renderNode(node, 1)) : null}
      </div>
    );
  };

  return (
    <>
      <div className="sec" id="inst-head">
        {instances ? t("On duty ({n})", { n: list.length }) : t("On duty")}
      </div>
      <div id="instances">
        {error === null ? null : (
          <div className="note">
            {"▲ "}
            <FailureInline failure={error} />
          </div>
        )}
        {error === null && instances && list.length === 0 ? (
          <div className="note">{t("No running instances.")}</div>
        ) : null}
        {error === null && instances && tree === undefined
          ? list.map((terminal) => instanceRow(terminal, 0, null))
          : null}
        {error === null && instances && tree !== undefined
          ? tree.length === 1 && tree[0]?.parent === null
            ? (tree[0]?.children ?? []).map((node) => renderNode(node, 0))
            : tree.map(groupHeader)
          : null}
      </div>
    </>
  );
}
