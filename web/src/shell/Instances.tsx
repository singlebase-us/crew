// 左栏上半：在岗实例的父子树（PLAN §4.8）。`/api/instances` 每 3 秒刷新一次。
//
// 折叠状态存在 localStorage（`crew-inst-collapsed`），和原实现一致：刷新页面不丢。
//
// 点一行就打开那个终端（`#term/<地址>`，用户 2026-11-28）：实例行和组头的上级行（Commander）都是。
// 名字本身是按钮，键盘用 Tab 到它再回车；展开 / 收起只由行首箭头负责。
// 行的顺序是「名称 + 任务 → 状态图标」（用户 2026-11-30）：状态只用行尾的图标表示，文字进
// `title` / `aria-label`，图标列在实例行和组头之间对齐。员工档案从左栏「员工」一节进。

import { type CSSProperties, type ReactNode } from "react";
import type { Deferred } from "../api/client";
import type { HcTerminal, InstanceGroup, InstanceNode, Instances } from "../api/types";
import { FailureInline } from "../widgets/Failure";
import { useCollapsed } from "./collapse";
import { statusIconOf } from "./instStatus";
import { useT } from "../i18n/I18nProvider";
import { shownInstance, spokenName, staffOfInstanceName } from "../naming";

const COLLAPSE_KEY = "crew-inst-collapsed";

function countNodes(nodes: InstanceNode[]): number {
  return nodes.reduce((sum, node) => sum + 1 + countNodes(node.children), 0);
}

/** 实例名默认是 `<员工>-<项目>`；取能匹配上的最长员工名。 */
function staffOfInstance(terminal: HcTerminal, staffNames: string[]): string | null {
  return staffOfInstanceName(terminal.name, staffNames);
}

export interface InstancesProps {
  instances: Instances | null;
  /** 失败存的是原始错误，渲染时才按当前语言展开。 */
  error: Deferred | null;
  staffNames: string[];
  /** 员工名 → title（DESIGN 第 24 条：在岗树以 title 为主名）。 */
  staffTitles: ReadonlyMap<string, string>;
  selected: string | null;
  /** 打开这个终端（PLAN §4.23）；非 crew 实例、Commander 也能开，所以按地址传。 */
  onTerminal: (address: string) => void;
}

export function InstancesPane({ instances, error, staffNames, staffTitles, selected, onTerminal }: InstancesProps) {
  const t = useT();
  // 名字按钮：整行的点击也开终端，这个按钮是给键盘的入口（行本身不可聚焦）。
  const openButton = (address: string, spoken: string, content: ReactNode) => (
    <button
      type="button"
      className="inst-open name"
      aria-label={t("Open the terminal of {name}", { name: spoken })}
      onClick={(event) => {
        event.stopPropagation();
        onTerminal(address);
      }}
    >
      {content}
    </button>
  );
  const [collapsed, toggle] = useCollapsed(COLLAPSE_KEY);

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
        aria-label={open ? t("Collapse list") : t("Expand list")}
        onClick={(event) => {
          event.stopPropagation();
          toggle(key);
        }}
      >
        {open ? "▾" : "▸"}
      </button>
    );
  };

  // 给人看的名字：title + 实例后缀；没有 title 就是实例名。地址只进悬浮提示。
  const spokenOf = (terminal: HcTerminal): string =>
    spokenName(shownInstance(terminal.name, staffNames, staffTitles)) ?? terminal.name ?? t("(unnamed)");
  const nameCell = (terminal: HcTerminal) => {
    const shown = shownInstance(terminal.name, staffNames, staffTitles);
    const content = !shown.titled ? (
      <span className="mono">{terminal.name ?? t("(unnamed)")}</span>
    ) : (
      <>
        {shown.main}
        {shown.suffix !== "" ? <span className="faint">{` ${shown.suffix}`}</span> : null}
      </>
    );
    return terminal.address ? openButton(terminal.address, spokenOf(terminal), content) : <span className="name">{content}</span>;
  };
  const tip = (terminal: HcTerminal) =>
    [terminal.name, terminal.address, terminal.agent, terminal.cwd].filter(Boolean).join(" · ");
  // 行尾的状态图标（用户 2026-11-30）：行里不再写状态文字，状态由 `title` / `aria-label` 说出；
  // `data-status` 只给 app.css 的悬停气泡用（原生 title 提示不在页面里，截图拿不到）。
  const statusIcon = (raw: string | null | undefined) => {
    const icon = statusIconOf(raw);
    const label = t(icon.label);
    return (
      <span
        className={`st inst-st ${icon.cls}`}
        role="img"
        data-status={label}
        title={label}
        aria-label={label}
      >
        {icon.glyph}
      </span>
    );
  };

  const instanceRow = (terminal: HcTerminal, depth: number, lead: ReactNode) => {
    const owner = staffOfInstance(terminal, staffNames);
    const title = tip(terminal);
    return (
      <div
        className={"row inst" + (owner !== null && owner === selected ? " sel" : "")}
        title={title}
        style={{ "--depth": depth } as CSSProperties}
        data-address={terminal.address}
        onClick={() => {
          if (terminal.address) onTerminal(terminal.address);
        }}
      >
        {lead}
        {nameCell(terminal)}
        {statusIcon(terminal.status ?? terminal.state)}
      </div>
    );
  };

  const renderNode = (node: InstanceNode, depth: number): ReactNode => {
    const terminal: HcTerminal = byAddress.get(node.address) ?? { address: node.address };
    const key = `n:${node.address}`;
    const open = !collapsed.has(key);
    const lead = node.children.length > 0 ? twisty(key) : <span className="twisty" />;
    const owner = staffOfInstance(terminal, staffNames);
    return (
      <div key={key}>
        <div
          className={"row inst" + (owner !== null && owner === selected ? " sel" : "")}
          title={tip(terminal)}
          style={{ "--depth": depth } as CSSProperties}
          data-address={node.address}
          onClick={() => onTerminal(node.address)}
        >
          {lead}
          {nameCell(terminal)}
          {node.cycle ? (
            <span className="faint" title={t("Parent-child cycle, cut here")}>
              ↺
            </span>
          ) : null}
          {open ? null : <span className="faint kids">{`+${countNodes(node.children)}`}</span>}
          {statusIcon(terminal.status ?? terminal.state)}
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
    // 上级（通常是 Commander 的终端）也能开；已经不在的不可点。
    const openable = parent !== null && !gone;
    const parentName = parent?.name ?? t("(unnamed)");
    const content = parent ? (
      <>
        {parent.name ? <span className="mono">{parent.name}</span> : <span>{t("(unnamed)")}</span>}
        {parent.agent ? <span className="faint">{` ${parent.agent}`}</span> : null}
        {parent.where ? <span className="faint">{` · ${parent.where}`}</span> : null}
      </>
    ) : (
      <span>{t("No parent terminal")}</span>
    );
    const label =
      openable && parent !== null ? (
        openButton(parent.address, parentName, content)
      ) : (
        <span className="name">{content}</span>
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
          data-address={parent?.address}
          onClick={openable && parent !== null ? () => onTerminal(parent.address) : undefined}
        >
          {twisty(key)}
          {label}
          {gone ? <span className="faint">{t("Gone")}</span> : null}
          <span className="r faint">{String(countNodes(group.children))}</span>
          {/* 没有上级终端就没有状态可说：只占位，保持和实例行的图标列对齐。 */}
          {parent === null ? <span className="inst-st" /> : statusIcon(parent.status ?? parent.state)}
        </div>
        {open ? group.children.map((node) => renderNode(node, 1)) : null}
      </div>
    );
  };

  return (
    <>
      <div className="sec" id="inst-head">
        {twisty("sec")}
        {instances ? t("On duty ({n})", { n: list.length }) : t("On duty")}
      </div>
      <div id="instances" hidden={collapsed.has("sec")}>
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
          ? list.map((terminal) => instanceRow(terminal, 0, <span className="twisty" />))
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
