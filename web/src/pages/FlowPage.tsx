// 协作图页（`#flow`，PLAN §4.16）：布局切换、铺满页面，图是主角；加载与错误状态。
//
// 这里只管数据与骨架；节点、连线、图例的样子在 `web/src/flow/view/*`（ui-designer）。
// 稳定句柄：`#flow`、`#flow-layout button[data-layout]`、`#flow-reset`、`#flow-fullscreen`。

import { useCallback, useEffect, useMemo, useState } from "react";

import { useFlow } from "../flow/useFlow";
import { exitFullscreen, useFullscreen } from "../flow/fullscreen";
import { spoken } from "../flow/label.ts";
import { RotateCcw } from "lucide-react";
import {
  LAYOUT_KEY,
  LAYOUTS,
  edgeStyleOf,
  layoutFlow,
  parseLayout,
  parsePins,
  pinsKey,
  type FlowGraph,
  type FlowNode,
  type LayoutName,
  type Pins,
  type SnapshotIcon,
} from "../flow/model.ts";
import { FlowCanvas, Legend, NODE_H, NODE_W } from "../flow/view/FlowCanvas";
import { FullscreenGlyph } from "../flow/view/FullscreenGlyph";
import type { Msg } from "../i18n/core";
import { useI18n } from "../i18n/I18nProvider";
import { endingWithParents, rowMenuItems } from "../rowActions";
import { ContextMenu, type MenuRequest } from "../widgets/ContextMenu";
import { visibleFlow } from "../shell/pendingEnd";
import { useEndTerminal } from "../shell/useEndTerminal";
import type { Ending } from "../shell/useOptimisticEnds";
import { FailureInline } from "../widgets/Failure";
import { Hint } from "../widgets/Tooltip.tsx";

const LAYOUT_KEY_OF: Record<LayoutName, Msg> = { tree: "Tree", radial: "Radial" };

function stored<T>(key: string, parse: (raw: string | null) => T): T {
  try {
    return parse(localStorage.getItem(key));
  } catch {
    return parse(null);
  }
}

function save(key: string, value: string): void {
  try {
    localStorage.setItem(key, value);
  } catch {
    // 隐私模式：不记住选择，不影响功能。
  }
}

export interface FlowPageProps {
  /** 根节点（组头）的目录（地址 → 目录）：根节点显示「title · 所在目录」（用户 2026-12-02）。 */
  rootDirs: ReadonlyMap<string, string>;
  /** 根节点的主名（地址 → title，认不出员工时是终端名）：没有 title 就用节点自己的名字。 */
  rootTitles: ReadonlyMap<string, string>;
  /** 员工名 → 档案里的 agent：hc 还没认出 agent（启动中）时，节点的标志按它画（同左栏，#417）。 */
  staffAgents: ReadonlyMap<string, string>;
  /**
   * 三处共用的状态快照（地址 → 图标，`App.tsx` 的 `instanceStatus`）：协作图的胶囊、光带、连线都按它算，
   * 和左栏、面板标题栏逐字一致，蓝和绿在同一帧切换（用户 2026-12-10）。在岗列表还没回来时为 `null`，
   * 图照自己那份回复算。
   */
  statuses: ReadonlyMap<string, SnapshotIcon> | null;
  onOpenTerminal: (address: string) => void;
  /** 节点的右键「打开档案」：选中这个员工（和左栏的同一个入口）。 */
  onOpenProfile: (name: string) => void;
  /** 节点的右键「退出」成功：`App` 重读在岗列表，并处理正开着的终端页。 */
  onEnded: (ended: readonly string[]) => void;
  /** 正在结束的终端（用户 2026-11-30）：节点和连到它的边都过滤掉。 */
  ending: Ending;
  /**
   * 把每次到手的图交给 `App`（「正在结束」集合据此确认哪些地址真的没了）；卸载时传 `null`，
   * 之后只看左栏的数据。
   */
  onFlowShown: (flow: FlowGraph | null) => void;
}

export function FlowPage({ rootDirs, rootTitles, staffAgents, statuses, onOpenTerminal, onOpenProfile, onEnded, ending, onFlowShown }: FlowPageProps) {
  const { t } = useI18n();
  const { flow, error, loading, refresh } = useFlow(statuses);
  const [menu, setMenu] = useState<MenuRequest | null>(null);
  // 结束一个终端（和左栏同一个动作）：点下去同一帧先从图上藏起来，成功后刷新协作图再交给 `App`。
  const end = useEndTerminal(ending, (ended) => {
    refresh();
    onEnded(ended);
  });
  const [layout, setLayout] = useState<LayoutName>(() => stored(LAYOUT_KEY, parseLayout));
  // 拖过的节点位置，每种布局一份，记在 localStorage，直到点「复位位置」（#296 demo）。
  const [pins, setPins] = useState<Pins>(() => stored(pinsKey(layout), parsePins));
  // 松手后的位置表：重铺视口时按它把拖出布局的节点也包进来（评审 P1-1）；拖动中不跟着变。
  const [settled, setSettled] = useState<Pins>(pins);
  // 位置表被整张换掉（换到另一种布局、复位拖过的位置）的次数：只有这时连同视口一起重铺，松手不重铺（#436）。
  const [fitEpoch, setFitEpoch] = useState(0);
  const full = useFullscreen();
  const isFull = full.on;

  // 正在结束的节点先不画（用户 2026-11-30）；确认结束前轮询带回来的旧图也过滤。
  const shown = useMemo(
    () => (flow === null ? null : visibleFlow(flow, ending.pending)),
    [flow, ending.pending],
  );
  // 每次到手的图都告诉 `App`：某一侧的数据不再列出这些地址，才算结束确认。
  useEffect(() => {
    onFlowShown(flow);
  }, [flow, onFlowShown]);
  useEffect(() => () => onFlowShown(null), [onFlowShown]);

  // 每次轮询带回来的 `nodes` 都是新数组，布局跟着重算（dagre，30 个节点时测不出代价）；位置没变时
  // `useGlide` 不排帧。
  const nodes = shown?.nodes;
  const shape = useMemo(
    () => (nodes === undefined ? null : layoutFlow({ nodes }, layout, { W: NODE_W, H: NODE_H })),
    [nodes, layout],
  );

  const choose = (next: LayoutName) => {
    setLayout(next);
    save(LAYOUT_KEY, next);
    const saved = stored(pinsKey(next), parsePins);
    setPins(saved);
    setSettled(saved);
    // 再点一次已选的布局不重铺：保住用户缩放、平移过的视口。
    if (next !== layout) setFitEpoch((n) => n + 1);
  };
  /** 拖动中只改内存，松手（`done`）才写 localStorage。 */
  const pin = useCallback(
    (next: Pins, done: boolean) => {
      setPins(next);
      if (!done) return;
      setSettled(next);
      save(pinsKey(layout), JSON.stringify(Object.fromEntries(next)));
    },
    [layout],
  );
  const resetPins = () => {
    setPins(new Map());
    setSettled(new Map());
    // 没拖过时复位什么也不变（视口也不动）；拖过才连同视口铺回去。
    if (pins.size > 0) setFitEpoch((n) => n + 1);
    save(pinsKey(layout), "{}");
  };
  // 已经不在图上的地址不再占着位置（下次重新上岗是新终端）。
  const livePins = useMemo(() => {
    if (nodes === undefined) return pins;
    const known = new Set(nodes.map((n) => n.address));
    return new Map([...pins].filter(([address]) => known.has(address)));
  }, [pins, nodes]);

  /**
   * 节点的右键菜单（用户 2026-11-30 追加）：和左栏的行用同一份菜单项（`rowActions.ts`）。
   * 员工节点有「打开档案」和「退出」；根节点（Commander）只有「退出」；已退出的节点不可结束。
   */
  const nodeMenu = (node: FlowNode, x: number, y: number) => {
    const spokenName = spoken(node) ?? t("(unnamed)");
    const ended = endingWithParents(node.address, flow?.nodes ?? []);
    const items = rowMenuItems(
      { staff: node.staff, address: node.present === false ? null : node.address },
      { openProfile: onOpenProfile, end: (address) => void end(address, ended) },
    );
    if (items.length === 0) return;
    setMenu({ x, y, label: t("Actions for {name}", { name: spokenName }), items });
  };
  const fullLabel = t(isFull ? "Exit full screen" : "Full screen");

  return (
    <div id="flow" className={isFull ? "body full" : "body"}>
      {/* 不再写「协作图」大标题：标签页与面板标题栏已经各写一次（用户 2026-12-09）。图例放在页头左边。 */}
      <div className="flow-head">
        <Legend />
        <div id="flow-layout" role="group" aria-label={t("Layout")}>
          {LAYOUTS.map((name) => (
            <button
              key={name}
              type="button"
              className={name === layout ? "btn on" : "btn"}
              data-layout={name}
              aria-pressed={name === layout}
              onClick={() => choose(name)}
            >
              {t(LAYOUT_KEY_OF[name])}
            </button>
          ))}
        </div>
        {/* 常驻（用户 2026-12-09）：没拖过时点了什么也不变。只有图标，名字在 aria-label，悬停时由统一的提示（#414）说。 */}
        <Hint label={t("Reset positions")}>
          <button id="flow-reset" type="button" className="btn icon" aria-label={t("Reset positions")} onClick={resetPins}>
            <RotateCcw size={14} aria-hidden="true" />
          </button>
        </Hint>
        <Hint
          label={t(isFull ? "Exit full screen (Esc)" : "Fill the page with the team flow; press Esc to exit")}
          // 提示开着时 Esc 被它拦下：悬停在这个按钮上按 Esc 也要一次就退出铺满（评审 P1-1）。
          onEscape={exitFullscreen}
        >
          <button
            id="flow-fullscreen"
            type="button"
            className={isFull ? "btn on" : "btn"}
            aria-pressed={isFull}
            aria-label={fullLabel}
            onClick={full.toggle}
          >
            <FullscreenGlyph exit={isFull} />
            <span className="lbl">{fullLabel}</span>
          </button>
        </Hint>
      </div>
      {error === null ? null : (
        <p className="banner" role="alert">
          {t(flow === null ? "Failed to read the team flow: " : "Failed to refresh the team flow, showing the previous data: ")}
          <FailureInline failure={error} />
        </p>
      )}
      <div className="flow-graph">
        {shown === null || shape === null ? (
          // 第一次就失败时原因已在上方横幅里，这里不再重复一句。
          loading ? (
            <p className="muted">{t("Loading…")}</p>
          ) : null
        ) : shown.nodes.length === 0 ? (
          <p className="muted">{t("No crew instance is on duty. After you start a staff member with crew run, this graph shows who assigns to whom.")}</p>
        ) : (
          <FlowCanvas
            flow={shown}
            shape={shape}
            edgeStyle={edgeStyleOf(layout)}
            pins={livePins}
            fitPins={settled}
            fitEpoch={fitEpoch}
            onPin={pin}
            rootDirs={rootDirs}
            rootTitles={rootTitles}
            staffAgents={staffAgents}
            onOpenTerminal={onOpenTerminal}
            onMenu={nodeMenu}
          />
        )}
      </div>
      {menu === null ? null : <ContextMenu menu={menu} onClose={() => setMenu(null)} />}
    </div>
  );
}
