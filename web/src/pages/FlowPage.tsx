// 协作图页（`#flow`，PLAN §4.16）：布局切换、铺满页面，图是主角；其他终端收在图下方的
// 停靠栏里（默认收起，只露一行），加载与错误状态。
//
// 这里只管数据与骨架；节点、连线、停靠栏、标记的样子在 `web/src/flow/view/*`（ui-designer）。
// 稳定句柄：`#flow`、`#flow-layout button[data-layout]`、`#flow-fullscreen`、`#flow-others`、
// `.flow-dock .dock-toggle`。

import { useEffect, useMemo, useState } from "react";

import { useFlow } from "../flow/useFlow";
import { useFullscreen } from "../flow/fullscreen";
import { spoken } from "../flow/label.ts";
import { DOCK_OPEN_KEY, LAYOUT_KEY, LAYOUTS, layoutFlow, parseDockOpen, parseLayout, type FlowGraph, type FlowNode, type LayoutName } from "../flow/model.ts";
import { FlowCanvas, NODE_H, NODE_W } from "../flow/view/FlowCanvas";
import { FlowDock } from "../flow/view/FlowDock";
import { FullscreenGlyph } from "../flow/view/FullscreenGlyph";
import type { Msg } from "../i18n/core";
import { useI18n } from "../i18n/I18nProvider";
import { endingWithParents, rowMenuItems } from "../rowActions";
import { ContextMenu, type MenuRequest } from "../widgets/ContextMenu";
import { visibleFlow } from "../shell/pendingEnd";
import { useEndTerminal } from "../shell/useEndTerminal";
import type { Ending } from "../shell/useOptimisticEnds";
import { FailureInline } from "../widgets/Failure";

const LAYOUT_KEY_OF: Record<LayoutName, Msg> = { tree: "Tree", stages: "Stages" };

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
  onOpenTerminal: (address: string) => void;
  /** 节点的右键「打开档案」：选中这个员工（和左栏的同一个入口）。 */
  onOpenProfile: (name: string) => void;
  /** 节点的右键「退出」成功：`App` 重读在岗列表，并处理正开着的终端页。 */
  onEnded: (ended: readonly string[]) => void;
  /** 正在结束的终端（用户 2026-11-30）：节点、连到它的边、停靠栏里的条目都过滤掉。 */
  ending: Ending;
  /**
   * 把每次到手的图交给 `App`（「正在结束」集合据此确认哪些地址真的没了）；卸载时传 `null`，
   * 之后只看左栏的数据。
   */
  onFlowShown: (flow: FlowGraph | null) => void;
}

export function FlowPage({ rootDirs, rootTitles, onOpenTerminal, onOpenProfile, onEnded, ending, onFlowShown }: FlowPageProps) {
  const { t } = useI18n();
  const { flow, error, loading, refresh } = useFlow();
  const [menu, setMenu] = useState<MenuRequest | null>(null);
  // 结束一个终端（和左栏同一个动作）：点下去同一帧先从图上藏起来，成功后刷新协作图再交给 `App`。
  const end = useEndTerminal(ending, (ended) => {
    refresh();
    onEnded(ended);
  });
  const [layout, setLayout] = useState<LayoutName>(() => stored(LAYOUT_KEY, parseLayout));
  const [dockOpen, setDockOpen] = useState<boolean>(() => stored(DOCK_OPEN_KEY, parseDockOpen));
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

  // 只有节点变了才重排；轮询回来同样的数据不重算。
  const nodes = shown?.nodes;
  const shape = useMemo(
    () => (nodes === undefined ? null : layoutFlow({ nodes }, layout, { W: NODE_W, H: NODE_H })),
    [nodes, layout],
  );

  const choose = (next: LayoutName) => {
    setLayout(next);
    save(LAYOUT_KEY, next);
  };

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
  const toggleDock = () => {
    const next = !dockOpen;
    setDockOpen(next);
    save(DOCK_OPEN_KEY, next ? "1" : "0");
  };
  const fullLabel = t(isFull ? "Exit full screen" : "Full screen");

  return (
    <div id="flow" className={isFull ? "body full" : "body"}>
      <div className="flow-head">
        <h2>{t("Team flow")}</h2>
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
        <button
          id="flow-fullscreen"
          type="button"
          className={isFull ? "btn on" : "btn"}
          aria-pressed={isFull}
          aria-label={fullLabel}
          title={t(isFull ? "Exit full screen (Esc)" : "Fill the page with the team flow; press Esc to exit")}
          onClick={full.toggle}
        >
          <FullscreenGlyph exit={isFull} />
          <span className="lbl">{fullLabel}</span>
        </button>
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
            rootDirs={rootDirs}
            rootTitles={rootTitles}
            onOpenTerminal={onOpenTerminal}
            onMenu={nodeMenu}
            fill={isFull}
          />
        )}
      </div>
      {shown !== null ? <FlowDock flow={shown} open={dockOpen} onToggle={toggleDock} /> : null}
      {menu === null ? null : <ContextMenu menu={menu} onClose={() => setMenu(null)} />}
    </div>
  );
}
