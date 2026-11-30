// 左栏上半：在岗实例的父子树（PLAN §4.8）。`/api/instances` 每 3 秒刷新一次。
//
// 折叠状态存在 localStorage（`crew-inst-collapsed`），和原实现一致：刷新页面不丢。
//
// 点一行就打开那个终端（`#term/<地址>`，用户 2026-11-28）：实例行和组头的上级行（Commander）都是。
// 名字本身是按钮，键盘用 Tab 到它再回车；展开 / 收起只由行首箭头负责。
// 行的顺序是「名称 + 任务 → 状态图标」（用户 2026-11-30）：状态只用行尾的图标表示，文字进
// `title` / `aria-label`，图标列在实例行和组头之间对齐。
// 右键行弹自己的菜单（打开档案、退出；用户 2026-11-30），拖动或 Alt+↑/↓ 在同一上级下调序，
// 顺序存 cookie（`rowOrder.ts`）。
// 退出（#249）走 `POST /api/terminals/<地址>/kill`：员工实例行点了就退，组头先弹确认，因为 hc
// 会连带结束它下面的实例。

import { type CSSProperties, type KeyboardEvent, type ReactNode, useRef } from "react";
import { explain, type Deferred } from "../api/client";
import { api } from "../api/endpoints";
import type { HcTerminal, InstanceGroup, InstanceNode, Instances } from "../api/types";
import { FailureInline } from "../widgets/Failure";
import { useCollapsed } from "./collapse";
import { type MenuItem, type MenuRequest } from "./ContextMenu";
import { useConfirm } from "./Dialog";
import { statusIconOf } from "./instStatus";
import { countInstances, groupStopMessage, stopFailure } from "./instTree";
import { arrange, itemKey, groupKey } from "./rowOrder";
import { type InstMove } from "./useRowOrder";
import { type RowDrag, useRowDrag } from "./useRowDrag";
import { useLang, useT } from "../i18n/I18nProvider";
import { shownInstance, spokenName, staffOfInstanceName } from "../naming";
import { useToast } from "./Toast";

const COLLAPSE_KEY = "crew-inst-collapsed";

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
  /** 右键菜单的「打开档案」：认得出员工时才有。 */
  onOpenProfile: (name: string) => void;
  /** 打开左栏的自定义右键菜单（菜单本体挂在 Aside 上，员工栏共用同一个）。 */
  onMenu: (menu: MenuRequest) => void;
  /** 记下的组顺序（`rowOrder.ts`）：组键 → 实例名。 */
  order: ReadonlyMap<string, string[]>;
  /** 拖动 / Alt+↑↓ 之后写回新顺序。 */
  onMove: InstMove;
  /** 结束了一个终端之后立刻重读一次在岗列表（不等 3 秒轮询）。 */
  onKilled: () => void;
}

export function InstancesPane({
  instances,
  error,
  staffNames,
  staffTitles,
  selected,
  onTerminal,
  onOpenProfile,
  onMenu,
  order,
  onMove,
  onKilled,
}: InstancesProps) {
  const t = useT();
  const lang = useLang();
  const notify = useToast();
  const [collapsed, toggle] = useCollapsed(COLLAPSE_KEY);
  const [confirmEl, confirm] = useConfirm();

  const list = instances?.terminals ?? [];
  const byAddress = new Map(list.map((terminal) => [terminal.address, terminal]));
  const tree = instances?.tree;

  // 这一轮渲染里见过的组键：写回顺序时用它清掉已经不存在的组。
  const liveGroups = useRef<Set<string>>(new Set()).current;
  liveGroups.clear();

  const nodeKey = (node: { address: string }): string =>
    itemKey(byAddress.get(node.address) ?? { address: node.address });

  /** 一组兄弟按记下的顺序排；没记过的（新出现的）保持接口给的顺序排在后面。 */
  const orderedChildren = <T extends { address: string }>(group: string, nodes: T[]): T[] => {
    liveGroups.add(group);
    const keys = nodes.map(nodeKey);
    const byKey = new Map(keys.flatMap((key, at) => {
      const node = nodes[at];
      return node === undefined ? [] : [[key, node] as const];
    }));
    return keys.length === 0
      ? []
      : arrange(order.get(group) ?? [], keys)
          .map((key) => byKey.get(key))
          .filter((node): node is T => node !== undefined);
  };

  const drag: RowDrag = useRowDrag((group, present, moving, target, after) => {
    onMove(group, present, moving, target, after, [...liveGroups]);
  });

  const announce = (spoken: string, position: number) => {
    notify({ text: t("Moved {name} to position {n}", { name: spoken, n: position }) });
  };

  /** 拖动落点 / 正在拖 的类名。 */
  const dragClass = (key: string): string => {
    if (drag.dragging === key) return " dragging";
    if (drag.drop === null || drag.drop.key !== key) return "";
    return drag.drop.after ? " drop-after" : " drop-before";
  };

  /**
   * 结束一个终端（#249）：员工实例行直接退；组头先确认，因为 hc 默认 `die_with_parent`，会连带
   * 结束它下面的实例。成功 / 失败都只发一条提示，不跳转（开着的终端页靠它自己的断开提示收尾）。
   */
  const stop = async (address: string, spoken: string, dependents: number) => {
    if (dependents > 0) {
      const ask = groupStopMessage(dependents);
      const ok = await confirm({
        title: t("End terminal {name}", { name: spoken }),
        message: t(ask.msg, ask.params),
        okLabel: t("End"),
        danger: true,
      });
      if (!ok) return;
    }
    try {
      await api.terminal.kill(address);
      notify({ text: t("Ended terminal {name}", { name: spoken }) });
      onKilled();
    } catch (err) {
      const problem = stopFailure(explain(err, t, lang));
      notify({ text: t(problem.msg, problem.params), error: true });
    }
  };

  /**
   * 右键菜单：「打开档案」（认得出员工时）和「退出」（有地址、且不是已在的组头时）。
   * 菜单本体挂在 Aside 上，员工行和实例行共用同一个。
   */
  const openMenu = (options: {
    owner: string | null;
    address: string | null;
    spoken: string;
    /** 组头：若它被结束，会连带结束几个实例；员工实例行是 0（不弹确认）。 */
    dependents: number;
    x: number;
    y: number;
  }) => {
    const items: MenuItem[] = [];
    const owner = options.owner;
    if (owner !== null) {
      items.push({ id: "profile", label: "Open profile", onSelect: () => onOpenProfile(owner) });
    }
    const address = options.address;
    const { spoken, dependents } = options;
    if (address !== null) {
      items.push({
        id: "stop",
        label: "End terminal",
        danger: true,
        onSelect: () => void stop(address, spoken, dependents),
      });
    }
    if (items.length === 0) return;
    onMenu({
      x: options.x,
      y: options.y,
      label: t("Actions for {name}", { name: spoken }),
      items,
    });
  };

  /** 行上的键盘：Alt+↑/↓ 在同一上级下调序，菜单键 / Shift+F10 弹同一个菜单。 */
  const onRowKeyDown = (
    event: KeyboardEvent<HTMLElement>,
    options: {
      key: string;
      group: string;
      present: string[];
      spoken: string;
      owner: string | null;
      address: string | null;
      dependents: number;
    },
  ) => {
    if (event.altKey && (event.key === "ArrowUp" || event.key === "ArrowDown")) {
      event.preventDefault();
      event.stopPropagation();
      const at = options.present.indexOf(options.key);
      const next = options.present[at + (event.key === "ArrowUp" ? -1 : 1)];
      if (at < 0 || next === undefined) return;
      onMove(options.group, options.present, options.key, next, event.key === "ArrowDown", [...liveGroups]);
      announce(options.spoken, at + (event.key === "ArrowDown" ? 2 : 0));
      return;
    }
    if (event.key === "ContextMenu" || (event.shiftKey && event.key === "F10")) {
      event.preventDefault();
      event.stopPropagation();
      const rect = event.currentTarget.getBoundingClientRect();
      openMenu({
        owner: options.owner,
        address: options.address,
        spoken: options.spoken,
        dependents: options.dependents,
        x: rect.left + 24,
        y: rect.top + rect.height,
      });
    }
  };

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

  // 名字按钮：整行的点击也开终端，这个按钮是给键盘的入口。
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
    return terminal.address ? openButton(terminal.address, spokenOf(terminal), content) : (
      <span className="name">{content}</span>
    );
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

  /** 实例行（树的叶子和节点、以及没有树时的平铺列表共用）。 */
  const instanceRow = (
    terminal: HcTerminal,
    depth: number,
    options: {
      key: string;
      group: string;
      present: string[];
      extra: ReactNode;
    },
  ) => {
    const owner = staffOfInstance(terminal, staffNames);
    const spoken = spokenOf(terminal);
    return (
      <div
        className={"row inst" + (owner !== null && owner === selected ? " sel" : "") + dragClass(options.key)}
        title={tip(terminal)}
        style={{ "--depth": depth } as CSSProperties}
        data-address={terminal.address}
        tabIndex={0}
        aria-keyshortcuts="Alt+ArrowUp Alt+ArrowDown"
        onClick={() => {
          if (terminal.address) onTerminal(terminal.address);
        }}
        onContextMenu={(event) => {
          event.preventDefault();
          event.stopPropagation();
          openMenu({
            owner,
            address: terminal.address,
            spoken,
            dependents: 0,
            x: event.clientX,
            y: event.clientY,
          });
        }}
        onKeyDown={(event) =>
          onRowKeyDown(event, {
            key: options.key,
            group: options.group,
            present: options.present,
            spoken,
            owner,
            address: terminal.address,
            dependents: 0,
          })
        }
        {...drag.row(options.key, options.group, options.present)}
      >
        {options.extra}
        {nameCell(terminal)}
        {statusIcon(terminal.status ?? terminal.state)}
      </div>
    );
  };

  const renderNode = (node: InstanceNode, depth: number, group: string, present: string[]): ReactNode => {
    const terminal: HcTerminal = byAddress.get(node.address) ?? { address: node.address };
    const key = `n:${node.address}`;
    const open = !collapsed.has(key);
    const lead = node.children.length > 0 ? twisty(key) : <span className="twisty" />;
    const kids = orderedChildren(nodeKey(node), node.children);
    return (
      <div key={key}>
        {instanceRow(terminal, depth, {
          key: nodeKey(node),
          group,
          present,
          extra: (
            <>
              {lead}
              {node.cycle ? (
                <span className="faint" title={t("Parent-child cycle, cut here")}>
                  ↺
                </span>
              ) : null}
              {open ? null : <span className="faint kids">{`+${countInstances(node.children)}`}</span>}
            </>
          ),
        })}
        {open ? kids.map((child) => renderNode(child, depth + 1, nodeKey(node), kids.map(nodeKey))) : null}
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
    const owner = parent === null ? null : staffOfInstance(parent, staffNames);
    const gk = groupKey(parent);
    const kids = orderedChildren(gk, group.children);
    /** 结束这一行会连带结束几个实例（hc 的 `die_with_parent`）：确认框要说出来。 */
    const dependents = countInstances(group.children);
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
    const rowTitle = parent
      ? gone
        ? t("Parent terminal {address} is gone", { address: parent.address })
        : t("Parent terminal {address} (not a crew instance)", { address: parent.address })
      : t("These instances have no parent terminal");
    return (
      <div key={key}>
        <div
          className={"row grp" + (gone ? " gone" : "")}
          title={rowTitle}
          data-address={parent?.address}
          tabIndex={0}
          onClick={openable && parent !== null ? () => onTerminal(parent.address) : undefined}
          onContextMenu={(event) => {
            event.preventDefault();
            if (parent === null || gone) return;
            event.stopPropagation();
            openMenu({
              owner,
              address: parent.address,
              spoken: parentName,
              dependents,
              x: event.clientX,
              y: event.clientY,
            });
          }}
          onKeyDown={(event) => {
            if (event.key === "ContextMenu" || (event.shiftKey && event.key === "F10")) {
              event.preventDefault();
              if (parent === null || gone) return;
              event.stopPropagation();
              const rect = event.currentTarget.getBoundingClientRect();
              openMenu({
                owner,
                address: parent.address,
                spoken: parentName,
                dependents,
                x: rect.left + 24,
                y: rect.top + rect.height,
              });
            }
          }}
        >
          {twisty(key)}
          {label}
          {gone ? <span className="faint">{t("Gone")}</span> : null}
          <span className="r faint">{String(countInstances(group.children))}</span>
          {/* 没有上级终端就没有状态可说：只占位，保持和实例行的图标列对齐。 */}
          {parent === null ? <span className="inst-st" /> : statusIcon(parent.status ?? parent.state)}
        </div>
        {open ? kids.map((node) => renderNode(node, 1, gk, kids.map(nodeKey))) : null}
      </div>
    );
  };

  // 平铺列表（接口还没给 tree）和「只有一个没有上级的组」也是同一套顺序：组键按「没有上级」算。
  const flatGroup = groupKey(null);
  const flat = orderedChildren(
    flatGroup,
    list.map((terminal) => ({ address: terminal.address })),
  ).flatMap((node) => {
    const terminal = byAddress.get(node.address);
    return terminal === undefined ? [] : [terminal];
  });
  const flatKeys = flat.map((terminal) => itemKey(terminal));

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
          ? flat.map((terminal) =>
              instanceRow(terminal, 0, {
                key: itemKey(terminal),
                group: flatGroup,
                present: flatKeys,
                extra: <span className="twisty" />,
              }),
            )
          : null}
        {error === null && instances && tree !== undefined
          ? tree.length === 1 && tree[0]?.parent === null
            ? (() => {
                const kids = orderedChildren(flatGroup, tree[0]?.children ?? []);
                const keys = kids.map(nodeKey);
                return kids.map((node) => renderNode(node, 0, flatGroup, keys));
              })()
            : tree.map(groupHeader)
          : null}
      </div>
      {confirmEl}
    </>
  );
}
