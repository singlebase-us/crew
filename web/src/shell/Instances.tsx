// 左栏上半：在岗实例的父子树（PLAN §4.8）。`/api/instances` 每 3 秒刷新一次。
//
// 折叠状态存在 localStorage（`crew-inst-collapsed`），和原实现一致：刷新页面不丢。
//
// 点一行就打开那个终端（`#term/<地址>`，用户 2026-11-28）：实例行和组头的上级行（Commander）都是。
// 名字本身是按钮，键盘用 Tab 到它再回车；展开 / 收起只由行首箭头负责。
// 行的顺序是「名称 + 任务 → 状态图标」（用户 2026-11-30）：状态只用行尾的图标表示，文字进
// `aria-label` 与悬停提示（`widgets/Tooltip.tsx`），图标列在实例行和组头之间对齐。
// 行本身没有悬停提示：地址、cwd、完整 doing、汇报对象这些是内部信息（用户 2026-12-09）。
// 右键行弹自己的菜单（打开档案、退出；用户 2026-11-30），拖动或 Alt+↑/↓ 在同一上级下调序，
// 顺序存 cookie（`rowOrder.ts`）。
// 退出（#249）走 `POST /api/terminals/<地址>/kill`：每一行（含组头）点了就退，不弹确认
// （用户 2026-11-30 12:34）。hc 会连带结束下级，所以菜单项算好这次一起结束的地址，
// 由 `App` 判断正开着的终端页要不要回空状态。点了同一帧先藏起来（`ending`），kill 在后台跑。

import { type CSSProperties, type KeyboardEvent, type ReactNode, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { type Deferred } from "../api/client";
import type { ChangesSummary, HcTerminal, InstanceGroup, InstanceNode, InstanceParent, Instances } from "../api/types";
import { ChangesBadge } from "../changes/ChangesBadge";
import { ChevronDown, ChevronRight, TriangleExclamationPoint } from "lucide-react";
import { FailureInline } from "../widgets/Failure";
import { StatusGlyph } from "../widgets/statusGlyph.tsx";
import { AgentIcon } from "../widgets/agentIcon.tsx";
import { Hint } from "../widgets/Tooltip.tsx";
import { agentIconOf } from "../widgets/agentIcon.ts";
import { useCollapsed } from "./collapse";
import { type MenuRequest } from "../widgets/ContextMenu";
import { instanceIcons, statusIconFor, type StatusIcon } from "./instStatus";
import { seenTurnOf, shownStatus } from "../seen";
import { useSeenWritten } from "../seenStore";
import { endingWith, endingWithParents, rowMenuItems } from "../rowActions";
import { useEndTerminal } from "./useEndTerminal";
import { visibleTerminals, visibleTree } from "./pendingEnd";
import { onDutyAddresses, shellName, shellRows } from "./shells";
import { encodeDrag, ROW_TYPE } from "../workspace/model/drag.ts";
import type { Ending } from "./useOptimisticEnds";
import { arrangeByKey, itemKey, groupKey, stableGroupKey, ROOT_ORDER_KEY } from "./rowOrder";
import { type InstMove } from "./useRowOrder";
import { addressSelector, type TermPlace, revealKeys } from "./focusRow";
import { type RowDrag, useRowDrag } from "./useRowDrag";
import { useT } from "../i18n/I18nProvider";
import { instanceNote, rootName, shownTerminal, spokenName, staffOfInstanceName } from "../naming";
import { doingLine } from "../doing";
import { useToast } from "./Toast";
import { ALIAS_MAX, aliasChange } from "./alias";
import { useAliasTerminal } from "./useAliasTerminal";

const COLLAPSE_KEY = "crew-inst-collapsed";

/**
 * 这一行属于哪个员工：终端上没有名字时服务端用 `crew.staff` label 补了 `staff`
 * （前台 `crew run`，PLAN §4.8）；网页 shell 里前台跑员工时既有名字也有 `staff`。
 * 否则按实例名 `<员工>-<项目>` 推。
 */
function staffOfInstance(terminal: { name?: string | null; staff?: string | null }, staffNames: string[]): string | null {
  return terminal.staff ?? staffOfInstanceName(terminal.name, staffNames);
}

/**
 * 在岗树里的一行文字（用户 2026-12-08）：一行不折，放不下时右端渐变淡出，不用「…」。
 * 名字行（主名 + faint 说明、组头的「title · 目录」）与 doing 行共用这一个部件；名字行里
 * 有多段 span 时整行作为一个淡出单元，不逐段淡。
 *
 * 渐变只在真的放不下时挂上（`scrollWidth > clientWidth`）：短文本一个像素也不淡，否则
 * 看上去像被截掉了。左栏拖动、窗口缩放会改宽度（`ResizeObserver`），文本换了也要重量；
 * 渲染后立刻量（`useLayoutEffect`），免得先画一帧没有渐变的文字再跳。
 *
 * 标记类叫 `faded`、不叫 `over`：`app.css` 的 `.count.over, .faint.over` 把超限计数染成 `--b`
 * （橙色，PLAN §4.9 的「超出上限」），doing 行也带 `faint`，借用 `over` 会让淡出的 doing 整行
 * 变成橙色（用户 2026-12-09 在真 app 里看到）。淡出只该减透明度，颜色一律保持原色。
 */
function FadeLine({ className, children }: { className?: string; children: ReactNode }) {
  const ref = useRef<HTMLSpanElement | null>(null);
  const [overflowing, setOverflowing] = useState(false);
  const measure = () => {
    const el = ref.current;
    if (el !== null) setOverflowing(el.scrollWidth > el.clientWidth + 1);
  };
  // 不写依赖：每次渲染后都重量一次。换掉文本时元素的宽度可能一个像素都不动，ResizeObserver
  // 收不到通知；只在尺寸变化时重量会漏掉「同样的宽度、更长的字」。
  useLayoutEffect(measure);
  useLayoutEffect(() => {
    const el = ref.current;
    if (el === null) return;
    const observer = new ResizeObserver(measure);
    observer.observe(el);
    return () => observer.disconnect();
  }, []);
  return (
    <span ref={ref} className={["fade", className, overflowing ? "faded" : ""].filter(Boolean).join(" ")}>
      {children}
    </span>
  );
}

/** 实例行上的改动徽标与右键「Changes」要的数据（crew-rs#327，ADR 0011 §3.1）。 */
export interface InstanceChanges {
  /** 地址 → 摘要（`/api/changes`）；还没读到或接口不可用时是空表，徽标与菜单项都不出现。 */
  byAddress: ReadonlyMap<string, ChangesSummary>;
  /** 在主区打开这个实例的整页改动页。 */
  open(address: string): void;
}

export interface InstancesProps {
  /**
   * 根节点（组头）的目录（用户 2026-12-02）：`term:<地址>` → cwd。它不在 `/api/instances` 里，
   * 由 `App` 从 `/api/terminals/<地址>/cwd` 读来（`shell/useRootDirs`）；还没有就是 undefined。
   */
  rootDirs: ReadonlyMap<string, string>;
  instances: Instances | null;
  /** 失败存的是原始错误，渲染时才按当前语言展开。 */
  error: Deferred | null;
  staffNames: string[];
  /** 员工名 → title（DESIGN 第 24 条：在岗树以 title 为主名）。 */
  staffTitles: ReadonlyMap<string, string>;
  /** 员工名 → 档案里的 agent（`/api/staff`）：hc 还没认出新实例的 agent 时按它画图标（用户 2026-12-09）。 */
  staffAgents: ReadonlyMap<string, string>;
  /** 工作区聚焦的终端地址：左栏圈这一行（用户 2026-12-02，照 VS Code 的「跟随活动编辑器」）。 */
  focus: string | null;
  /**
   * 这个地址该圈哪一节的行（`focusRow` 算好的唯一一行）：同一地址同时在实例树和 Shell 组里时
   * 只圈实例行。
   */
  focusPlace: TermPlace | null;
  /** 打开这个终端（PLAN §4.23）；非 crew 实例、Commander 也能开，所以按地址传。 */
  onTerminal: (address: string) => void;
  /** 右键「向右 / 向下分屏打开」（PLAN §4.26）。 */
  onSplit: (address: string, where: "right" | "down") => void;
  /** 右键「新标签页打开」（PLAN §4.26「左栏」）。 */
  onOpenTab: (address: string) => void;
  /** 工作区里已经打开的终端（内容键 `term:<地址>`）：行尾打「已打开」标记（§4.26「左栏」）。 */
  openKeys: ReadonlySet<string>;
  /** 右键菜单的「打开档案」：认得出员工时才有。 */
  onOpenProfile: (name: string) => void;
  /** 打开左栏的自定义右键菜单（菜单本体挂在 Aside 上，员工栏共用同一个）。 */
  onMenu: (menu: MenuRequest) => void;
  /** 记下的组顺序（`rowOrder.ts`）：组键 → 实例名。 */
  order: ReadonlyMap<string, string[]>;
  /** 拖动 / Alt+↑↓ 之后写回新顺序。 */
  onMove: InstMove;
  /**
   * 结束了一个终端：`ended` 是这次一起结束的地址（含被连带结束的下级），`App` 用它重读在岗
   * 列表，并在正开着这些终端页时回空状态。
   */
  onEnded: (ended: readonly string[]) => void;
  /**
   * 正在结束的终端（用户 2026-11-30）：点下去先藏起来，kill 在后台跑；渲染时把集合里的
   * 地址连同子树过滤掉，刷新回来还带着它们也不画。
   */
  ending: Ending;
  /** 改好了一个显示名（`crew.alias`）：`App` 重读在岗列表，名字立刻换成新的。 */
  onRenamed: () => void;
  changes: InstanceChanges;
}

export function InstancesPane({
  rootDirs,
  instances,
  error,
  staffNames,
  staffTitles,
  staffAgents,
  focus,
  focusPlace,
  onTerminal,
  onSplit,
  onOpenTab,
  openKeys,
  onOpenProfile,
  onMenu,
  order,
  onMove,
  onEnded,
  ending,
  onRenamed,
  changes,
}: InstancesProps) {
  const t = useT();
  const notify = useToast();
  const [collapsed, toggle, expand] = useCollapsed(COLLAPSE_KEY);
  const end = useEndTerminal(ending, onEnded);
  // 改名（`crew alias` 写 `crew.alias`）：正在编辑的行地址、打开时的显示名与输入框里的文字；
  // 一次提交后清空，回车后的失焦不会再发一次（`renamingRef` 先清掉）。
  const [renaming, setRenaming] = useState<string | null>(null);
  const renamingRef = useRef<string | null>(null);
  /** 打开编辑框那一刻的显示名：提交时与它比较，一样就不发请求（评审 R-2）。 */
  const aliasBefore = useRef<string | null>(null);
  const draft = useRef("");
  const renameNow = useAliasTerminal(onRenamed);
  const startRename = (value: { address: string; name?: string | null; alias?: string | null }) => {
    aliasBefore.current = value.alias ?? null;
    draft.current = value.alias ?? "";
    renamingRef.current = value.address;
    setRenaming(value.address);
  };
  /**
   * 双击进编辑要等指针对这次点击的收尾跑完（评审 R-1）：行上的两次 click 会先调 `onTerminal`，
   * 它在指针点击后用 `requestAnimationFrame` 把焦点送进终端；输入框要在这之后挂上才抢得回来。
   * 输入框一挂上就是可输入控件，终端接上 WS 时也会让一步（`term/session/focusPolicy.ts`）。
   */
  const startRenameAfterClicks = (value: { address: string; name?: string | null; alias?: string | null }) => {
    requestAnimationFrame(() => requestAnimationFrame(() => startRename(value)));
  };
  const finishRename = (commit: boolean) => {
    const address = renamingRef.current;
    const before = aliasBefore.current;
    renamingRef.current = null;
    setRenaming(null);
    if (!commit || address === null) return;
    const change = aliasChange(before, draft.current);
    if (change.kind === "keep") return;
    void renameNow(address, change.alias);
  };

  // 正在结束的行 / 子树先不画（用户 2026-11-30）：同一帧消失，kill 在后台跑。
  const list = visibleTerminals(instances?.terminals ?? [], ending.pending);
  const staffRows = onDutyAddresses(list);
  // 网页新开的 shell 单独一组（PLAN §4.26「左栏」）：读不到时是 `null`，画「读不到」而不是「没有」。
  // 同一终端在岗区已经列着（前台 `crew run`）时不再画一遍（`shellRows`）。
  const shells = shellRows(instances?.shells ?? null, ending.pending, staffRows);
  const byAddress = new Map(list.map((terminal) => [terminal.address, terminal]));
  /** 菜单 / 双击按地址找回要改名的那一行：实例、网页 shell、组头的上级终端都在左栏里列着。 */
  const renameAt = (address: string) => {
    const value =
      byAddress.get(address) ??
      shells?.find((shell) => shell.address === address) ??
      instances?.tree.find((group) => group.parent?.address === address)?.parent;
    if (value !== undefined && value !== null) startRename(value);
  };
  const tree = instances === null ? undefined : visibleTree(instances.tree, ending.pending);

  // 聚焦的终端藏在折叠着的组里时，先把父项展开再滚过去（用户 2026-12-02，照 VS Code 的
  // `explorer.autoReveal`：选中并滚进视野）。只在焦点换行时展开，之后用户手动收起不再抢回来。
  const revealedFocus = useRef<string | null>(null);
  const pendingReveal = useRef(false);
  useEffect(() => {
    if (focus === null) {
      revealedFocus.current = null;
      pendingReveal.current = false;
      return;
    }
    if (revealedFocus.current !== focus) {
      revealedFocus.current = focus;
      pendingReveal.current = true;
      const shellAddresses = new Set(
        (shells ?? []).flatMap((shell) => (shell.address ? [shell.address] : [])),
      );
      const missing = revealKeys(tree ?? [], focus, shellAddresses).filter((key) => collapsed.has(key));
      if (missing.length > 0) {
        expand(missing);
        return;
      }
    }
    if (!pendingReveal.current) return;
    const row = document.querySelector(addressSelector(focus));
    // 还没列到左栏（或正被结束）时下一轮再试。
    if (row === null) return;
    pendingReveal.current = false;
    row.scrollIntoView({ block: "nearest" });
  }, [focus, collapsed, expand, shells, tree]);

  // 这一轮渲染里见过的组键：写回顺序时用它清掉已经不存在的组。
  const liveGroups = useRef<Set<string>>(new Set()).current;
  liveGroups.clear();

  const nodeKey = (node: { address: string }): string =>
    itemKey(byAddress.get(node.address) ?? { address: node.address });

  /** 一组兄弟按记下的顺序排；没记过的（新出现的）保持接口给的顺序排在后面。 */
  const orderedChildren = <T extends { address: string }>(group: string, nodes: T[]): T[] => {
    liveGroups.add(group);
    return arrangeByKey(order.get(group) ?? [], nodes, nodeKey);
  };

  // 组头的键见过一次就记住：`hc list` 的全量列表某次失败时上级的 `name` 会变成 null，
  // 这时沿用上一次的键，组头顺序不会抖一下（`stableGroupKey`）。
  const seenRootKeys = useRef<Map<string, string>>(new Map()).current;
  /** 一个顶层组（组头）的键：上级的名字（没有名字用地址），没有上级的组共用一个 `-`。 */
  const rootGroupKey = (group: InstanceGroup): string => {
    const key = stableGroupKey(group.parent, seenRootKeys);
    if (group.parent?.address && group.parent.name) seenRootKeys.set(group.parent.address, key);
    return key;
  };
  /**
   * 顶层组（组头）按记下的顺序排；新出现的组保持接口给的顺序排在后面，消失的组忽略。
   * 这份顺序和组内顺序同一份 cookie（`ROOT_ORDER_KEY`），只能在同一层之间拖动。
   */
  const orderedGroups = (groups: readonly InstanceGroup[]): InstanceGroup[] =>
    arrangeByKey(order.get(ROOT_ORDER_KEY) ?? [], groups, rootGroupKey);

  const drag: RowDrag = useRowDrag((group, present, moving, target, after) => {
    onMove(group, present, moving, target, after, [...liveGroups]);
  });

  const announce = (spoken: string, position: number) => {
    notify({ text: t("Moved {name} to position {n}", { name: spoken, n: position }) });
  };

  /** 拖动落点 / 正在拖 的类名。`afterOnWrapper` 为真时「放到后面」的线画在整组（含子行）的下边。 */
  const dragClass = (key: string, afterOnWrapper = false): string => {
    if (drag.dragging === key) return " dragging";
    if (drag.drop === null || drag.drop.key !== key) return "";
    if (afterOnWrapper && drag.drop.after) return "";
    return drag.drop.after ? " drop-after" : " drop-before";
  };

  /**
   * 右键菜单：「打开档案」（认得出员工时）和「退出」（有地址时）。菜单项和协作图上的节点共用
   * `rowActions.ts` 的 `rowMenuItems`；菜单本体挂在 Aside 上，员工行和实例行共用同一个。
   */
  const openMenu = (options: {
    owner: string | null;
    address: string | null;
    spoken: string;
    /** 这次结束会一起结束的地址（子树，hc 的 `die_with_parent`）。 */
    ended: readonly string[];
    x: number;
    y: number;
  }) => {
    const address = options.address;
    const items = rowMenuItems(
      { staff: options.owner, address },
      {
        openProfile: (owner) => onOpenProfile(owner),
        end: (target) => void end(target, options.ended),
        split: onSplit,
        openTab: onOpenTab,
        rename: renameAt,
        // 只有改动列表里有的实例（带 `crew.project` 标签、本机、本项目）才有这一项。
        ...(address !== null && changes.byAddress.has(address) ? { changes: changes.open } : {}),
      },
    );
    if (items.length === 0) return;
    onMenu({
      x: options.x,
      y: options.y,
      label: t("Actions for {name}", { name: options.spoken }),
      items,
    });
  };

  /** 行上的键盘：Alt+↑/↓ 在同一上级下调序，菜单键 / Shift+F10 弹同一个菜单。 */
  const onRowKeyDown = (
    event: KeyboardEvent<HTMLElement>,
    options: {
      key: string;
      group: string;
      present: readonly string[];
      spoken: string;
      owner: string | null;
      address: string | null;
      ended: readonly string[];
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
        ended: options.ended,
        x: rect.left + 24,
        y: rect.top + rect.height,
      });
    }
  };

  const twisty = (key: string) => {
    const open = !collapsed.has(key);
    return (
      <Hint label={open ? t("Collapse list") : t("Expand list")}>
        <button
          type="button"
          className="twisty"
          aria-expanded={open}
          aria-label={open ? t("Collapse list") : t("Expand list")}
          onClick={(event) => {
            event.stopPropagation();
            toggle(key);
          }}
        >
          {open ? <ChevronDown size={12} aria-hidden="true" /> : <ChevronRight size={12} aria-hidden="true" />}
        </button>
      </Hint>
    );
  };

  /**
   * 改名输入框（和标签页重命名同一套交互，PLAN §4.26）：初值是已有显示名或空、`placeholder` 是现在
   * 显示的名字；回车提交、Esc 取消、清空回默认名字、失焦也算提交，但内容与打开时一样就不发请求。
   * `data-rename` 是验证脚本的句柄；双击不再进编辑（`onDoubleClick` 停住）。
   */
  const renameInput = (value: { address: string; name?: string | null; alias?: string | null }) => (
    <input
      type="text"
      className="inst-rename name"
      data-rename={value.address}
      aria-label={t("Rename {name}", { name: spokenOf(value) })}
      placeholder={spokenOf(value)}
      maxLength={ALIAS_MAX}
      defaultValue={draft.current}
      autoFocus
      onFocus={(event) => event.currentTarget.select()}
      onChange={(event) => {
        draft.current = event.target.value;
      }}
      onClick={(event) => event.stopPropagation()}
      onDoubleClick={(event) => event.stopPropagation()}
      onPointerDown={(event) => event.stopPropagation()}
      onKeyDown={(event) => {
        event.stopPropagation();
        if (event.key === "Enter") {
          event.preventDefault();
          finishRename(true);
        } else if (event.key === "Escape") {
          event.preventDefault();
          finishRename(false);
        }
      }}
      onBlur={() => finishRename(true)}
    />
  );

  // 名字按钮：整行的点击也开终端，这个按钮是给键盘的入口。有 doing 时多一行（`has-doing`），
  // 按钮变成两行的列，第一行名字、第二行 doing 都只占一行，放不下时右端渐变淡出（用户 2026-12-08）。
  const openButton = (address: string, spoken: string, content: ReactNode, hasDoing = false) => (
    <button
      type="button"
      className={"inst-open name" + (hasDoing ? " has-doing" : "")}
      aria-label={t("Open the terminal of {name}", { name: spoken })}
      onClick={(event) => {
        event.stopPropagation();
        onTerminal(address);
      }}
    >
      {content}
    </button>
  );

  // 给人看的名字：title + 实例后缀；没有 title 就是员工名、实例名。地址不显示（用户 2026-12-09：内部信息）。
  const shownOf = (terminal: { name?: string | null; staff?: string | null; alias?: string | null }) =>
    shownTerminal(
      { instance: terminal.name, staff: terminal.staff, alias: terminal.alias },
      staffNames,
      staffTitles,
    );
  const spokenOf = (terminal: HcTerminal): string =>
    spokenName(shownOf(terminal)) ?? t("(unnamed)");
  // 两行（用户 2026-12-08，推翻 2026-12-03 的「一行，不要两行」）：有「在干什么」（`crew.doing`，
  // PLAN §4.33）就放到名字下面一行显示（不折行，放不下右端渐变淡出，见 `FadeLine`）；没有时
  // 照旧是名字 + 实例后缀一行，整行（主名 + faint 说明）也由同一个 `FadeLine` 淡出。
  // doing 仍然代替实例后缀（见 `instanceNote`）。
  const nameCell = (terminal: HcTerminal) => {
    // 员工名要按实例名补出来：派出去的实例有终端名、不带 `crew.staff`，显示名右边仍要认得出是谁；
    // 网页 shell 里前台跑员工时两道都有（名字 `shell-<n>` 不算它的实例后缀，见 `naming.ts`）。
    const names = { instance: terminal.name, staff: staffOfInstance(terminal, staffNames), alias: terminal.alias };
    const shown = shownOf(terminal);
    const note = instanceNote(shown, names, doingLine(terminal.doing));
    // 改名时输入框顶替名字那一行；有 doing 就把它留在下面，进去前后行高一样（用户 2026-12-08：
    // 双击改名时整行塌成一行、样式突然对不上）。
    if (renaming === terminal.address) {
      return note.doing ? (
        <span className="name">
          {renameInput(terminal)}
          <FadeLine className="faint inst-doing">{note.text}</FadeLine>
        </span>
      ) : (
        renameInput(terminal)
      );
    }
    const main = !shown.titled ? <span className="mono">{shown.main ?? t("(unnamed)")}</span> : shown.main;
    const content = note.doing ? (
      <>
        <FadeLine>{main}</FadeLine>
        <FadeLine className="faint inst-doing">{note.text}</FadeLine>
      </>
    ) : (
      <FadeLine>
        {main}
        {note.text !== "" ? <span className="faint">{` ${note.text}`}</span> : null}
      </FadeLine>
    );
    return terminal.address ? openButton(terminal.address, spokenOf(terminal), content, note.doing) : (
      <span className={"name" + (note.doing ? " has-doing" : "")}>{content}</span>
    );
  };
  // coding agent 图标（用户 2026-12-08）：放在展开箭头之后、名字之前；没有 agent 或认不出的
  // 行也留一格，`/api/instances` 晚一拍带上 agent 时名字列不会左右跳。
  // 刚派出去的实例 hc 还没认出 agent（报的是 zsh 之类），这时按员工档案里的 agent 画（用户 2026-12-09）；
  // 认出来之后以 hc 为准（`agentIconOf`）。
  const agentIcon = (agent: string | null | undefined, staffAgent: string | null) => (
    <span className="agent-slot">
      <AgentIcon agent={agent} staffAgent={staffAgent} />
    </span>
  );
  /** 员工名 → 档案里的 agent；认不出员工时 null（`/api/staff` 还没加载完也走这条路）。 */
  const staffAgentOf = (owner: string | null): string | null =>
    owner === null ? null : staffAgents.get(owner) ?? null;
  // 行尾的状态图标（用户 2026-11-30）：行里不再写状态文字，状态由 `aria-label` 说出，悬停时
  // 统一提示组件再显示一遍（`widgets/Tooltip.tsx`）。
  const statusIcon = (icon: StatusIcon) => {
    const label = t(icon.label);
    return (
      <Hint label={label}>
        <span className={`st inst-st ${icon.cls}`} role="img" aria-label={label}>
          <StatusGlyph name={icon.name} />
        </span>
      </Hint>
    );
  };

  // 工作区里已经有的终端只留行的 `data-open="1"`（用户 2026-12-02 去掉了行尾那个强调色小圆点：
  // 打开一个标签页不该在员工栏亮一个点）。

  /**
   * 这一行的状态图标：与面板标题栏同一个 `instanceIcons`（评审 P2-2）——完成 / 空闲按已读轮次、crew 实例刚启动时
   * 「启动中」、自己不在工作而下级在工作时「等待中」（用户 2026-12-07 / 12-09 / 12-10）。不靠 `/api/staff`：
   * `terminals` 本来就是 `hc ls --label crew=1` 的结果，员工档案没加载完也要能显示启动中。
   */
  const seenWritten = useSeenWritten();
  const icons = useMemo(
    () => instanceIcons(instances, (parent) => staffOfInstance(parent, staffNames) !== null, seenWritten),
    [instances, staffNames, seenWritten],
  );
  const iconWithReports = (terminal: HcTerminal | InstanceParent, crew: boolean) =>
    icons.get(terminal.address) ??
    statusIconFor(
      shownStatus(terminal.status, terminal.turn, seenTurnOf(terminal, seenWritten)) ?? null,
      terminal.state,
      crew,
      terminal.agent,
    );

  /** 实例行（树的叶子和节点、以及没有树时的平铺列表共用）。 */
  const instanceRow = (
    terminal: HcTerminal,
    depth: number,
    options: {
      key: string;
      group: string;
      present: string[];
      /** 这次结束会一起结束的地址（子树）；平铺列表里的叶子就是它自己。 */
      ended: readonly string[];
      extra: ReactNode;
      /** 下级（树节点的 children）；平铺列表里为空。 */
      children: readonly InstanceNode[];
    },
  ) => {
    const owner = staffOfInstance(terminal, staffNames);
    const spoken = spokenOf(terminal);
    // 改名时也留两行：输入框顶替名字那一行，doing 仍在下面（`nameCell`），进去前后行高不变。
    const hasDoing = doingLine(terminal.doing) !== null;
    return (
      <div
        className={
          "row inst" +
          (hasDoing ? " has-doing" : "") +
          (focusPlace === "instance" && terminal.address === focus ? " sel" : "") +
          dragClass(options.key)
        }
        style={{ "--depth": depth } as CSSProperties}
        data-address={terminal.address}
        data-open={terminal.address && openKeys.has(`term:${terminal.address}`) ? "1" : undefined}
        tabIndex={0}
        aria-keyshortcuts="Alt+ArrowUp Alt+ArrowDown"
        onClick={() => {
          if (terminal.address) onTerminal(terminal.address);
        }}
        onDoubleClick={() => startRenameAfterClicks(terminal)}
        onContextMenu={(event) => {
          event.preventDefault();
          event.stopPropagation();
          openMenu({
            owner,
            address: terminal.address,
            spoken,
            ended: options.ended,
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
            ended: options.ended,
          })
        }
        {...drag.row(options.key, options.group, options.present, renaming !== terminal.address, terminal.address === undefined ? null : { address: terminal.address })}
      >
        {options.extra}
        {agentIcon(terminal.agent, staffAgentOf(owner))}
        {nameCell(terminal)}
        {/* 改动徽标在名字与 main 的状态图标之间；无改动时不占位。 */}
        {terminal.address ? (
          <ChangesBadge
            summary={changes.byAddress.get(terminal.address)}
            name={spoken}
            onOpen={() => changes.open(terminal.address ?? "")}
          />
        ) : null}
        {statusIcon(iconWithReports(terminal, true))}
      </div>
    );
  };

  const renderNode = (node: InstanceNode, depth: number, group: string, present: string[]): ReactNode => {
    const terminal: HcTerminal = byAddress.get(node.address) ?? { address: node.address };
    const key = `n:${node.address}`;
    const open = !collapsed.has(key);
    const lead = node.children.length > 0 ? twisty(key) : <span className="twisty" />;
    const kids = orderedChildren(nodeKey(node), node.children);
    // 结束这一行会连带结束它的下级（hc 的 `die_with_parent`）。
    const ended = endingWith(node.address, [node]);
    return (
      <div key={key}>
        {instanceRow(terminal, depth, {
          key: nodeKey(node),
          group,
          present,
          ended,
          children: node.children,
          extra: (
            <>
              {lead}
              {node.cycle ? (
                <Hint label={t("Parent-child cycle, cut here")}>
                  <span className="faint" role="img" aria-label={t("Parent-child cycle, cut here")}>
                    ↺
                  </span>
                </Hint>
              ) : null}
            </>
          ),
        })}
        {open ? kids.map((child) => renderNode(child, depth + 1, nodeKey(node), kids.map(nodeKey))) : null}
      </div>
    );
  };

  const groupHeader = (group: InstanceGroup, rootPresent: readonly string[]) => {
    const parent = group.parent;
    const key = `g:${parent ? parent.address : "-"}`;
    const open = !collapsed.has(key);
    const gone = parent !== null && parent.present === false;
    // 上级（通常是 Commander 的终端）也能开；已经不在的不可点。
    const openable = parent !== null && !gone;
    const shown = parent === null ? null : shownOf(parent);
    const parentName = (shown === null ? null : spokenName(shown)) ?? t("(unnamed)");
    const owner = parent === null ? null : staffOfInstance(parent, staffNames);
    const parentAgent = staffAgentOf(owner);
    const gk = groupKey(parent);
    const kids = orderedChildren(gk, group.children);
    /** 结束组头会连带结束它下面所有实例（hc 的 `die_with_parent`）。 */
    const ended =
      parent === null ? [] : [parent.address, ...group.children.flatMap((node) => endingWith(node.address, [node]))];
    // 组头就是根节点（`tree.map(groupHeader)` 只画最上层）：显示「title · 所在目录」（用户 2026-12-02，
    // 目录从 `/cwd` 读来，还没回来时只有 title）。组头和员工行一样一行显示；这里不要 40 列
    // 中间省略（`rootName` 的最后一个参数为 false），完整的最后一段交给右端渐变（用户 2026-12-08，
    // 同日撤回 #380 的「整段折行」）。协作图节点仍用中间省略。
    const root =
      parent === null
        ? null
        : rootName(parent.alias ?? staffTitles.get(owner ?? ""), parent.name, rootDirs.get(parent.address), false);
    const content =
      parent === null ? (
        <span>{t("No parent terminal")}</span>
      ) : root === null ? (
        <span className="mono">{t("(unnamed)")}</span>
      ) : (
        root
      );
    // 组头自己有 doing 时和实例行一样放名字下面显示（用户 2026-12-08），两行都不折行，
    // 各自放不下时右端渐变淡出。
    const parentDoing = parent === null ? null : doingLine(parent.doing);
    const labelContent =
      parentDoing === null ? <FadeLine>{content}</FadeLine> : (
        <>
          <FadeLine>{content}</FadeLine>
          <FadeLine className="faint inst-doing">{parentDoing}</FadeLine>
        </>
      );
    const label =
      parent !== null && renaming === parent.address ? (
        // 和实例行一样：输入框顶替名字那一行，有 doing 就留在下面，进去前后行高不变。
        parentDoing === null ? (
          renameInput(parent)
        ) : (
          <span className="name">
            {renameInput(parent)}
            <FadeLine className="faint inst-doing">{parentDoing}</FadeLine>
          </span>
        )
      ) : openable && parent !== null ? (
        openButton(parent.address, parentName, labelContent, parentDoing !== null)
      ) : (
        <span className={"name" + (parentDoing !== null ? " has-doing" : "")}>{labelContent}</span>
      );
    const spoken = parent === null ? t("No parent terminal") : parentName;
    // 展开着、下面还有子行时，「放到后面」的线要画在整个组的下面（子行之后），不能画在组头和
    // 子行之间——那条线会被读成「插到第一个子行前面」（评审 2026-12-08，P1-1）。
    const kidsShown = open && group.children.length > 0;
    const afterOnWrapper = kidsShown && drag.drop !== null && drag.drop.key === gk && drag.drop.after;
    return (
      <div key={key} className={afterOnWrapper ? "grp-wrap drop-after" : "grp-wrap"}>
        <div
          className={
            "row grp" +
            (parentDoing === null ? "" : " has-doing") +
            (gone ? " gone" : "") +
            (focusPlace === "group" && parent !== null && parent.address === focus ? " sel" : "") +
            dragClass(gk, kidsShown)
          }
          data-address={parent?.address}
          data-open={parent !== null && openKeys.has(`term:${parent.address}`) ? "1" : undefined}
          tabIndex={0}
          aria-keyshortcuts="Alt+ArrowUp Alt+ArrowDown"
          onClick={openable && parent !== null ? () => onTerminal(parent.address) : undefined}
          onDoubleClick={openable && parent !== null ? () => startRenameAfterClicks(parent) : undefined}
          onContextMenu={(event) => {
            event.preventDefault();
            if (parent === null || gone) return;
            event.stopPropagation();
            openMenu({
              owner,
              address: parent.address,
              spoken: parentName,
              ended,
              x: event.clientX,
              y: event.clientY,
            });
          }}
          onKeyDown={(event) => {
            if (
              (parent === null || gone) &&
              (event.key === "ContextMenu" || (event.shiftKey && event.key === "F10"))
            ) {
              event.preventDefault();
              return;
            }
            onRowKeyDown(event, {
              key: gk,
              group: ROOT_ORDER_KEY,
              present: rootPresent,
              spoken,
              owner,
              address: parent?.address ?? null,
              ended,
            });
          }}
          {...drag.row(
            gk,
            ROOT_ORDER_KEY,
            rootPresent,
            // 改名时不能拖：拖选输入框里的文字会被 HTML5 拖放抢走（评审 2026-12-08，P1-2）。
            renaming !== parent?.address,
            openable && parent !== null ? { address: parent.address } : null,
          )}
        >
          {twisty(key)}
          {agentIcon(parent?.agent, parentAgent)}
          {label}
          {/* 没有图标可画的 agent（opencode、gemini、zsh……）仍在名字后写出名字，信息不会因为
              换成图标而丢掉；pi / claude / codex 由图标 + 提示给出，不再重复。刚启动的实例 hc 报的是
              `zsh`，档案里的 agent 已经画成图标，这时不再多写一个 `zsh`。 */}
          {parent?.agent && agentIconOf(parent.agent, parentAgent) === null ? (
            <FadeLine className="faint">{` ${parent.agent}`}</FadeLine>
          ) : null}
          {gone ? <FadeLine className="faint">{t("Gone")}</FadeLine> : null}
          {/* 没有上级终端就没有状态可说：只占位，保持和实例行的图标列对齐。组头只有认得出员工时
              才算 crew 实例：网页里新开的组头没状态仍是问号。 */}
          {parent === null ? (
            <span className="inst-st" />
          ) : (
            statusIcon(iconWithReports(parent, owner !== null))
          )}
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
  // 平铺列表没有树可走，按 `parent` 指针算子树：结束一个实例也会带走它的下级。
  const parents = list.flatMap((terminal) =>
    terminal.address === undefined ? [] : [{ address: terminal.address, parent: terminal.parent ?? null }],
  );

  /**
   * 网页新开的 shell（PLAN §4.26「左栏」）：列在在岗树下面，名字 · cwd；点击、右键和实例行一样
   * （右键没有「打开档案」——shell 不属于任何员工）。读不到 `shells` 时只画一行「读不到」。
   */
  const shellSection = () => {
    const open = !collapsed.has("shells");
    const rows = shells ?? [];
    return (
      <>
        <div className="sec" id="shell-head">
          {twisty("shells")}
          {shells === null ? t("Shells") : t("Shells ({n})", { n: rows.length })}
        </div>
        <div id="shells" hidden={!open}>
          {shells === null ? <div className="note">{t("The shell list could not be read.")}</div> : null}
          {shells !== null && rows.length === 0 ? <div className="note">{t("No shells opened from the page.")}</div> : null}
          {rows.map((shell) => {
            const name = shellName(shell);
            const cwd = shell.cwd ?? null;
            return (
              <div
                key={shell.address}
                className={
                  "row inst shell" +
                  (openKeys.has(`term:${shell.address}`) ? " open" : "") +
                  (focusPlace === "shell" && shell.address === focus ? " sel" : "")
                }
                data-address={shell.address}
                data-open={openKeys.has(`term:${shell.address}`) ? "1" : undefined}
                tabIndex={0}
                draggable={renaming !== shell.address}
                onDragStart={(event) => {
                  // 拖到工作区的面板上就在那儿打开这个 shell（WK5）；shell 没有调序，只带这一份载荷。
                  event.dataTransfer.effectAllowed = "move";
                  event.dataTransfer.setData(ROW_TYPE, encodeDrag({ kind: "row", address: shell.address }));
                }}
                onClick={() => onTerminal(shell.address)}
                onContextMenu={(event) => {
                  event.preventDefault();
                  event.stopPropagation();
                  openMenu({
                    owner: null,
                    address: shell.address,
                    spoken: name,
                    ended: [shell.address],
                    x: event.clientX,
                    y: event.clientY,
                  });
                }}
                onKeyDown={(event) => {
                  if (event.key !== "ContextMenu" && !(event.shiftKey && event.key === "F10")) return;
                  event.preventDefault();
                  event.stopPropagation();
                  const rect = event.currentTarget.getBoundingClientRect();
                  openMenu({
                    owner: null,
                    address: shell.address,
                    spoken: name,
                    ended: [shell.address],
                    x: rect.left + 24,
                    y: rect.top + rect.height,
                  });
                }}
                onDoubleClick={() => startRenameAfterClicks(shell)}
              >
                <span className="twisty" />
                {renaming === shell.address ? renameInput(shell) : <span className="mono">{name}</span>}
                {cwd === null ? null : <span className="faint shell-cwd">{cwd}</span>}
              </div>
            );
          })}
        </div>
      </>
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
            <TriangleExclamationPoint size={12} aria-hidden="true" />{" "}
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
                ended: endingWithParents(terminal.address ?? "", parents),
                extra: <span className="twisty" />,
                children: [],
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
            : (() => {
                const roots = orderedGroups(tree);
                const rootKeys = roots.map(rootGroupKey);
                return roots.map((group) => groupHeader(group, rootKeys));
              })()
          : null}
      </div>
      {instances === null ? null : shellSection()}
    </>
  );
}
