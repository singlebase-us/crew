// 协作图的画布：React Flow + 自定义节点与边（PLAN §4.16 视觉层）。
//
// 只接收 props（FlowGraph 和布局结果），不发请求、不引数据 hook。
// 画父子线和蓝色工作路径；悬停或键盘聚焦一个节点时，它和它的父、子节点保持不透明、其余变淡。
//
// CSP：节点坐标由 React Flow 写进 style（CSSOM，不受 CSP 拦截）；我们自己只用 style 传 CSS 变量
// （`--flow-h`），颜色、线型、动效都在 app.css 的 flow 段。
// 稳定句柄：`.node[data-address]`（员工另带 `data-staff`）、`.node.lit`、`.edge[data-kind][data-from][data-to]`。

import "@xyflow/react/dist/base.css";
import {
  BaseEdge,
  Controls,
  Handle,
  Position,
  ReactFlow,
  getSmoothStepPath,
  useReactFlow,
  type AriaLabelConfig,
  type Edge,
  type EdgeProps,
  type Node,
  type NodeHandle,
  type NodeProps,
} from "@xyflow/react";
import {
  createContext,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type KeyboardEvent,
} from "react";
import {
  fillViewport,
  routeThrough,
  type FlowGraph,
  type FlowNode,
  type Point,
  type Shape,
  type Status,
} from "../model.ts";
import { primary, secondary, spoken, suffix } from "../label.ts";
import { rootName } from "../../naming.ts";
import { doingLine } from "../../doing.ts";
import type { Msg } from "../../i18n/core";
import { useT, type TFn } from "../../i18n/I18nProvider";

/** 节点尺寸：布局按它摆位置。 */
export const NODE_W = 216;
export const NODE_H = 46;

/** 状态一定和字形一起出现，不只靠颜色（同左栏实例树）。 */
export const STATUS_GLYPH: Record<Status, string> = { working: "●", idle: "◐", blocked: "▲", done: "✓" };
export const STATUS_KEY: Record<Status, Msg> = { working: "working", idle: "idle", blocked: "blocked", done: "done" };

export interface FlowCanvasProps {
  flow: FlowGraph;
  shape: Shape;
  /** 根节点的目录（地址 → 目录）：根节点显示「title · 所在目录」（用户 2026-12-02）。 */
  rootDirs: ReadonlyMap<string, string>;
  /** 根节点的主名（地址 → title）：根节点显示「title · 所在目录」（用户 2026-12-02）。 */
  rootTitles: ReadonlyMap<string, string>;
  /** 点节点打开它的终端（PLAN §4.23）；员工和根（Commander）都一样，终端已经不在的节点不可点。 */
  onOpenTerminal: (address: string) => void;
  /** 右键 / 菜单键节点：交给页面弹同一个菜单（PLAN §4.8）；画布自己不发请求。 */
  onMenu: (node: FlowNode, x: number, y: number) => void;
  /** 全屏：画布高度跟容器走（CSS 撑满），视口改为 fitView，滚轮缩放。 */
  fill?: boolean;
}

/** 画布四周的留白（屏幕像素）。右边另留出缩放按钮的宽度，按钮不压最右一列节点。 */
const PAD = 16;
const CONTROLS_W = 44;
/** 自动缩放的下限：再小字就读不了，宁可横向拖动。 */
const MIN_AUTO_ZOOM = 0.6;

function controlsAria(t: TFn): Partial<AriaLabelConfig> {
  return {
    "controls.ariaLabel": t("Canvas zoom"),
    "controls.zoomIn.ariaLabel": t("Zoom in"),
    "controls.zoomOut.ariaLabel": t("Zoom out"),
    "controls.fitView.ariaLabel": t("Fit view"),
  };
}

// ---- 节点内容 ----

// 节点上的名字由 `../label.ts` 的纯函数决定（DESIGN 第 24 条）：正文不出现地址。

/** 什么名字都没有的终端（例如已经不在的父终端）：正文写「未命名」，地址在悬浮提示里。 */
function nameOf(node: FlowNode, t: TFn): string {
  return spoken(node) ?? t("(unnamed)");
}

interface Chip {
  key: string;
  text: string;
  tone: "warn" | "soft";
  title: string;
}

/** 节点第二行右侧的小标记：`↺ 环`。 */
function chips(node: FlowNode, t: TFn): Chip[] {
  const out: Chip[] = [];
  if (node.cycle) out.push({ key: "cycle", text: t("↺ cycle"), tone: "warn", title: t("Parent-child cycle, link cut") });
  return out;
}

function hover(node: FlowNode, t: TFn): string {
  const lines = [nameOf(node, t)];
  if (node.staff !== null && node.staff !== primary(node)) lines.push(t("staff: {staff}", { staff: node.staff }));
  if (node.name !== null && node.name !== primary(node)) lines.push(t("instance: {name}", { name: node.name }));
  if (node.model !== null) lines.push(t("model: {model}", { model: node.model }));
  if (node.doing !== null) lines.push(t("doing: {doing}", { doing: node.doing }));
  if (node.reportSource === "commander") lines.push(t("reports to the Commander: the labelled instance is gone"));
  if (node.reportSource === "parent") lines.push(t("reports to its launcher: the labelled instance is gone"));
  lines.push(
    t("status: {glyph} {text}", { glyph: STATUS_GLYPH[node.status], text: t(STATUS_KEY[node.status]) }) +
      (node.rawStatus !== null && node.rawStatus !== node.status ? t(" (hc: {raw})", { raw: node.rawStatus }) : ""),
  );
  lines.push([node.where, node.address].filter((p) => p !== null && p !== "").join(" · "));
  if (node.present === false) lines.push(t("terminal is gone"));
  for (const c of chips(node, t)) lines.push(t("{text}: {title}", { text: c.text, title: c.title }));
  if (node.present !== false) lines.push(t("click to open its terminal"));
  return lines.join("\n");
}

// ---- 交互：焦点（悬停 / 键盘）与打开终端 ----

interface Interact {
  enter: (address: string) => void;
  leave: () => void;
  open: (node: FlowNode) => void;
  menu: (node: FlowNode, x: number, y: number) => void;
}

const InteractContext = createContext<Interact>({
  enter: () => {},
  leave: () => {},
  open: () => {},
  menu: () => {},
});

interface StaffData extends Record<string, unknown> {
  node: FlowNode;
  /** 根节点（组头）的目录：`/api/instances` 的 `parent` 没有 `cwd`，由页面从 `/cwd` 读来（用户 2026-12-02）。 */
  root: string | null;
  /** 根节点的主名（title；认不出员工时是终端名）。 */
  rootTitle: string | null;
}
interface LaneData extends Record<string, unknown> {
  alt: boolean;
}
interface TreeData extends Record<string, unknown> {
  lit: boolean;
  /** 回退来的汇报对象（标签指向的实例已不在）：虚线。 */
  fallback: boolean;
  bends: Point[] | undefined;
}

type StaffNodeT = Node<StaffData, "staff">;
type LaneNodeT = Node<LaneData, "lane">;
type TreeEdgeT = Edge<TreeData, "tree">;

/**
 * 连接点：父子线从右侧中点出、左侧中点进。位置和 app.css 的 `.port` 一致（1px 的点，居中压在节点边框上），
 * 同时写进节点的 `handles`：受控节点每次换对象，xyflow 都会丢掉量过的连接点，等重新测量才画线——悬停一变
 * 整图的线会闪一帧。直接给出位置，线就不依赖测量。
 */
const PORTS = [
  { id: "p-in", type: "target", position: Position.Left, at: 0.5, cls: "port" },
  { id: "p-out", type: "source", position: Position.Right, at: 0.5, cls: "port" },
] as const;

function portBounds(W: number, H: number): NodeHandle[] {
  return PORTS.map((p) => ({
    id: p.id,
    type: p.type,
    position: p.position,
    x: (p.position === Position.Left ? 0 : W) - 0.5,
    y: H * p.at - 0.5,
    width: 1,
    height: 1,
  }));
}

function Ports() {
  return (
    <>
      {PORTS.map((p) => (
        <Handle key={p.id} type={p.type} position={p.position} id={p.id} className={p.cls} isConnectable={false} />
      ))}
    </>
  );
}

function StaffNode({ data }: NodeProps<StaffNodeT>) {
  const t = useT();
  const { node, root, rootTitle } = data;
  // 根节点（组头）显示「title · 所在目录」（用户 2026-12-02）：目录还没回来时只有名字，和以前一样。
  // 与左栏组头共用 `rootName`：员工 title → 终端名 → 目录，两处显示同一个名字（评审 P2）。
  const main = node.kind === "root" ? rootName(rootTitle, node.name, root) : null;
  const act = useContext(InteractContext);
  const gone = node.present === false;
  const clickable = !gone;
  const onKey = (event: KeyboardEvent) => {
    if (event.key === "Enter" || event.key === " ") {
      event.preventDefault();
      act.open(node);
      return;
    }
    // 菜单键 / Shift+F10：和鼠标右键同一个菜单，位置用节点的左上角（键盘没有鼠标点）。
    if (event.key === "ContextMenu" || (event.shiftKey && event.key === "F10")) {
      event.preventDefault();
      event.stopPropagation();
      const rect = event.currentTarget.getBoundingClientRect();
      act.menu(node, rect.left + 24, rect.top + rect.height);
    }
  };
  const tail = suffix(node);
  const title = gone ? t("terminal is gone") : secondary(node);
  const model = gone || node.kind === "root" ? "" : (node.model ?? "");
  const fallback = title === "" && model === "" ? (node.agent ?? "") : "";
  // 第二行优先写「在干什么」（crew.doing，PLAN §4.33）；title、模型在悬浮提示里。
  const doing = gone ? null : doingLine(node.doing);
  const cls = ["node", node.kind, node.lit ? "lit" : "", gone ? "gone" : ""].filter((c) => c !== "").join(" ");
  const state = t(STATUS_KEY[node.status]);
  const label = clickable
    ? t("Open the terminal of {name} ({state})", { name: nameOf(node, t), state })
    : t("{name} ({state})", { name: nameOf(node, t), state });
  return (
    <div
      className={cls}
      data-address={node.address}
      data-staff={node.staff ?? undefined}
      data-kind={node.kind}
      data-status={node.status}
      title={hover(node, t)}
      tabIndex={0}
      role={clickable ? "link" : "group"}
      aria-label={label}
      onClick={clickable ? () => act.open(node) : undefined}
      onKeyDown={onKey}
      onContextMenu={(event) => {
        event.preventDefault();
        event.stopPropagation();
        act.menu(node, event.clientX, event.clientY);
      }}
      onMouseEnter={() => act.enter(node.address)}
      onMouseLeave={act.leave}
      onFocus={() => act.enter(node.address)}
      onBlur={act.leave}
    >
      <Ports />
      <span className="rail" aria-hidden="true" />
      <div className="l1">
        <span className="glyph" aria-hidden="true">
          {STATUS_GLYPH[node.status]}
        </span>
        <span className="name">{main ?? primary(node) ?? t("(unnamed)")}</span>
        {tail !== "" ? <span className="tail">{tail}</span> : null}
        {node.kind === "root" ? <span className="kind">{t("root")}</span> : null}
      </div>
      <div className="l2">
        {doing !== null ? (
          <span className="sub doing">{doing}</span>
        ) : (
          <span className="sub">
            {title}
            {title !== "" && model !== "" ? " · " : ""}
            {model !== "" ? <span className="model">{model}</span> : null}
            {fallback !== "" ? <span className="model">{fallback}</span> : null}
          </span>
        )}
        {chips(node, t).map((c) => (
          <span key={c.key} className={`chip ${c.tone}`} data-mark={c.key} title={c.title}>
            {c.text}
          </span>
        ))}
      </div>
    </div>
  );
}

function LaneNode({ data }: NodeProps<LaneNodeT>) {
  return <div className={data.alt ? "lane alt" : "lane"} aria-hidden="true" />;
}

/** 折线加圆角（半径不超过相邻两段各自的一半）。点列相邻两点只差 x 或只差 y。 */
function roundedPath(pts: readonly Point[], radius: number): string {
  const first = pts[0];
  if (first === undefined) return "";
  let d = `M${first.x},${first.y}`;
  for (let i = 1; i < pts.length - 1; i++) {
    const [u, p, w] = [pts[i - 1] as Point, pts[i] as Point, pts[i + 1] as Point];
    const r = Math.min(radius, Math.hypot(p.x - u.x, p.y - u.y) / 2, Math.hypot(w.x - p.x, w.y - p.y) / 2);
    const ux = Math.sign(p.x - u.x);
    const uy = Math.sign(p.y - u.y);
    const wx = Math.sign(w.x - p.x);
    const wy = Math.sign(w.y - p.y);
    d += `L${p.x - ux * r},${p.y - uy * r}Q${p.x},${p.y} ${p.x + wx * r},${p.y + wy * r}`;
  }
  const last = pts[pts.length - 1] as Point;
  return `${d}L${last.x},${last.y}`;
}

function TreeEdge({ source, target, sourceX, sourceY, targetX, targetY, sourcePosition, targetPosition, data }: EdgeProps<TreeEdgeT>) {
  // 有 dagre 给的拐点就沿它走（跨列的长边不穿过中间的节点）；没有才退回 smoothstep。
  const bends = data?.bends;
  const path =
    bends === undefined
      ? getSmoothStepPath({ sourceX, sourceY, targetX, targetY, sourcePosition, targetPosition, borderRadius: 8 })[0]
      : roundedPath(routeThrough({ x: sourceX, y: sourceY }, { x: targetX, y: targetY }, bends), 8);
  return (
    <BaseEdge
      path={path}
      className={["edge tree", data?.lit ? "lit" : "", data?.fallback ? "fallback" : ""].filter((c) => c !== "").join(" ")}
      data-kind="report"
      data-from={source}
      data-to={target}
      interactionWidth={0}
    />
  );
}

const nodeTypes = { staff: StaffNode, lane: LaneNode };
const edgeTypes = { tree: TreeEdge };

/** 全屏时视口的边距与缩放范围：不放大到超过 1 倍（字不会糊）。 */
const FILL_OPT = { margin: PAD, reserve: CONTROLS_W, minZoom: 0.2, maxZoom: 1 };

/**
 * 布局、可用尺寸或全屏状态变了才重设视口：轮询不会把用户拖过、缩放过的视图弹回去。
 * 全屏时的视口由 `fillViewport` 按容器尺寸算好传进来，进出全屏、窗口变化都会重设。
 */
function AutoView({ x, y, zoom }: { x: number; y: number; zoom: number }) {
  const { setViewport } = useReactFlow();
  useEffect(() => {
    void setViewport({ x, y, zoom });
  }, [setViewport, x, y, zoom]);
  return null;
}

// ---- 图例 ----

function Legend() {
  const t = useT();
  const statuses: Status[] = ["working", "blocked", "done", "idle"];
  const cls: Record<Status, string> = { working: "w", blocked: "b", done: "d", idle: "i" };
  return (
    <ul className="flow-legend" aria-label={t("Legend")}>
      {statuses.map((s) => (
        <li key={s}>
          <span className={`st ${cls[s]}`}>{STATUS_GLYPH[s]}</span>
          {t(STATUS_KEY[s])}
        </li>
      ))}
      <li>
        <svg className="swatch" width={22} height={10} viewBox="0 0 22 10" aria-hidden="true">
          <path className="edge-lit-sample" d="M1,5 H21" />
        </svg>
        {t("active path")}
      </li>
      <li>
        <svg className="swatch" width={22} height={10} viewBox="0 0 22 10" aria-hidden="true">
          <path className="edge-fallback-sample" d="M1,5 H21" />
        </svg>
        {t("reports to a fallback")}
      </li>
      <li>
        <svg className="swatch" width={22} height={12} viewBox="0 0 22 12" aria-hidden="true">
          <rect className="gone-box" x={1} y={1} width={20} height={10} rx={2} />
        </svg>
        {t("terminal is gone")}
      </li>
    </ul>
  );
}

// ---- 画布 ----

export function FlowCanvas({ flow, shape, rootDirs, rootTitles, onOpenTerminal, onMenu, fill = false }: FlowCanvasProps) {
  const t = useT();
  const [focus, setFocus] = useState<string | null>(null);

  const interact = useMemo<Interact>(
    () => ({
      enter: (address) => setFocus(address),
      leave: () => setFocus(null),
      open: (node) => {
        if (node.present !== false) onOpenTerminal(node.address);
      },
      menu: (node, x, y) => onMenu(node, x, y),
    }),
    [onOpenTerminal, onMenu],
  );

  // 焦点节点在轮询之间消失了：放掉焦点，免得全图一直是淡的。
  const known = useMemo(() => new Set(flow.nodes.map((n) => n.address)), [flow.nodes]);
  const live = focus !== null && known.has(focus) ? focus : null;

  const labelOf = useMemo(() => {
    const byAddress = new Map(flow.nodes.map((n) => [n.address, nameOf(n, t)]));
    return (address: string) => byAddress.get(address) ?? address;
  }, [flow.nodes, t]);

  /** 焦点和它的父母、孩子：其余节点变淡。 */
  const near = useMemo(() => {
    if (live === null) return null;
    const out = new Set([live]);
    for (const n of flow.nodes) {
      if (n.address === live && n.parent !== null && known.has(n.parent)) out.add(n.parent);
      if (n.parent === live) out.add(n.address);
    }
    return out;
  }, [flow.nodes, live, known]);

  const nodes = useMemo<(StaffNodeT | LaneNodeT)[]>(() => {
    const lanes: LaneNodeT[] = shape.lanes.map((l, i) => ({
      id: `lane:${l.key}`,
      type: "lane",
      position: { x: l.x, y: l.y },
      width: l.w,
      height: l.h,
      zIndex: -1,
      data: { alt: i % 2 === 1 },
      className: "lane-node",
      draggable: false,
      selectable: false,
      focusable: false,
    }));
    const ports = portBounds(shape.W, shape.H);
    const staff: StaffNodeT[] = flow.nodes.flatMap((n) => {
      const p = shape.pos.get(n.address);
      if (p === undefined) return [];
      return [
        {
          id: n.address,
          type: "staff",
          position: p,
          width: shape.W,
          height: shape.H,
          handles: ports,
          data: { node: n, root: rootDirs.get(n.address) ?? null, rootTitle: rootTitles.get(n.address) ?? null },
          className: near !== null && !near.has(n.address) ? "is-dim" : near !== null && n.address === live ? "is-focus" : "",
          draggable: false,
          selectable: false,
          focusable: false,
        },
      ];
    });
    return [...lanes, ...staff];
  }, [flow, shape, near, live, rootDirs, rootTitles]);

  const edges = useMemo<TreeEdgeT[]>(() => {
    // 亮的边后画，压在暗的边上面。
    return [...flow.links].sort((a, b) => Number(a.lit) - Number(b.lit)).map((l) => ({
      id: `p:${l.from}>${l.to}`,
      type: "tree",
      source: l.from,
      target: l.to,
      sourceHandle: "p-out",
      targetHandle: "p-in",
      data: { lit: l.lit, fallback: l.fallback, bends: shape.bends.get(`${l.from}>${l.to}`) },
      // xyflow 默认念「Edge from t12j to t14m」：换成名字和关系。
      ariaLabel: t(l.lit ? "{to} reports to {from} (active path)" : "{to} reports to {from}", {
        from: labelOf(l.from),
        to: labelOf(l.to),
      }),
      className: live !== null && l.from !== live && l.to !== live ? "is-dim" : "",
      selectable: false,
      focusable: false,
    }));
  }, [flow, shape, live, labelOf, t]);

  // 自动视口：按可用宽度缩放（最小 MIN_AUTO_ZOOM），画布高度跟着缩放后的图走，页面自己滚动。
  const boxRef = useRef<HTMLDivElement>(null);
  const [boxW, setBoxW] = useState(0);
  const [boxH, setBoxH] = useState(0);
  useEffect(() => {
    const box = boxRef.current;
    if (box === null) return;
    const measure = () => {
      setBoxW(Math.floor(box.clientWidth));
      setBoxH(Math.floor(box.clientHeight));
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(box);
    return () => observer.disconnect();
  }, []);
  const zoom = boxW === 0 ? 1 : Math.max(MIN_AUTO_ZOOM, Math.min(1, (boxW - 2 * PAD - CONTROLS_W) / Math.max(1, shape.width)));
  const zoomQ = Math.round(zoom * 1000) / 1000;
  const height = Math.ceil(shape.height * zoomQ + 2 * PAD);
  const box = { "--flow-h": height } as CSSProperties;
  const view =
    fill && boxW > 0 && boxH > 0
      ? fillViewport({ w: boxW, h: boxH }, { w: shape.width, h: shape.height }, FILL_OPT)
      : { x: PAD, y: PAD, zoom: zoomQ };

  return (
    <InteractContext.Provider value={interact}>
      <Legend />
      <div
        ref={boxRef}
        className={`flow-rf ${shape.layout}${live !== null ? " has-focus" : ""}${fill ? " fill" : ""}`}
        style={box}
        role="group"
        aria-label={t(["Team flow: {n} node", "Team flow: {n} nodes"], { n: flow.nodes.length })}
      >
        <ReactFlow
          nodes={nodes}
          edges={edges}
          nodeTypes={nodeTypes}
          edgeTypes={edgeTypes}
          defaultViewport={{ x: PAD, y: PAD, zoom: zoomQ }}
          minZoom={0.2}
          maxZoom={2}
          nodesDraggable={false}
          nodesConnectable={false}
          nodesFocusable={false}
          edgesFocusable={false}
          elementsSelectable={false}
          disableKeyboardA11y
          zoomOnScroll={fill}
          zoomOnDoubleClick={false}
          panOnScroll={false}
          preventScrolling={fill}
          ariaLabelConfig={controlsAria(t)}
          proOptions={{ hideAttribution: true }}
        >
          <AutoView {...view} />
          <Controls showInteractive={false} position="bottom-right" fitViewOptions={{ padding: 0.05, maxZoom: 1 }} />
        </ReactFlow>
      </div>
    </InteractContext.Provider>
  );
}
