// 协作图的画布：React Flow + 自定义节点与边（PLAN §4.16 视觉层，FL3）。
//
// 只接收 props（FlowGraph 和布局结果），不发请求、不引数据 hook。
// 默认只画父子线和蓝色工作路径；消息线按 `mode` 决定：「不画」「悬停时」（只画与焦点相连的）
// 「全部」。悬停或键盘聚焦一个节点时，它和一跳邻居保持不透明、其余变淡。
//
// CSP：节点坐标由 React Flow 写进 style（CSSOM，不受 CSP 拦截）；我们自己只用 style 传 CSS 变量
// （`--flow-h`、`--msg-w`、`--x`、`--y`），颜色、线型、动效都在 app.css 的 flow 段。
// 稳定句柄：`.node[data-address]`（员工另带 `data-staff`）、`.node.lit`、`.edge[data-kind][data-from][data-to]`。

import "@xyflow/react/dist/base.css";
import {
  BaseEdge,
  Controls,
  EdgeLabelRenderer,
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
  messageEdges,
  messagesOf,
  curvePath,
  fillViewport,
  msgCurve,
  neighbours,
  placePills,
  routeThrough,
  type DrawnMessage,
  type FlowGraph,
  type FlowMessage,
  type FlowNode,
  type Box,
  type Curve,
  type MessageMode,
  type Point,
  type Side,
  type Shape,
  type Status,
} from "../model.ts";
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
  onOpenStaff: (staff: string) => void;
  /** 消息线的显示方式（FL3）；默认「悬停时」。 */
  mode?: MessageMode;
  /** 全屏：画布高度跟容器走（CSS 撑满），视口改为 fitView，滚轮缩放。 */
  fill?: boolean;
}

/** 画布四周的留白（屏幕像素）。右边另留出缩放按钮的宽度，按钮不压最右一列节点。 */
const PAD = 16;
const CONTROLS_W = 44;
/** 自动缩放的下限：再小字就读不了，宁可横向拖动。 */
const MIN_AUTO_ZOOM = 0.6;
/** 离开节点后焦点保留多久：留时间把鼠标移到次数胶囊上读提示。 */
const LEAVE_MS = 300;

function controlsAria(t: TFn): Partial<AriaLabelConfig> {
  return {
    "controls.ariaLabel": t("Canvas zoom"),
    "controls.zoomIn.ariaLabel": t("Zoom in"),
    "controls.zoomOut.ariaLabel": t("Zoom out"),
    "controls.fitView.ariaLabel": t("Fit view"),
  };
}

// ---- 节点内容 ----

export function primary(node: FlowNode): string {
  if (node.kind === "root") return node.name ?? node.address;
  return node.staff ?? node.name ?? node.address;
}

/** 实例名去掉员工名前缀后剩下的部分（`architect-agent-flow` → `agent-flow`），区分同一员工的多个实例。 */
function suffix(node: FlowNode): string {
  if (node.kind !== "staff" || node.staff === null || node.name === null || node.name === node.staff) return "";
  return node.name.startsWith(`${node.staff}-`) ? node.name.slice(node.staff.length + 1) : node.name;
}

interface Chip {
  key: string;
  text: string;
  tone: "warn" | "soft";
  title: string;
}

/** 节点第二行右侧的小标记：`≈` 推测的会话、`⚠ 格式已变化`、`未定位`、`↺ 环`。 */
function chips(node: FlowNode, t: TFn): Chip[] {
  const out: Chip[] = [];
  const s = node.session;
  if (s !== null) {
    if (s.location.match === "guess") out.push({ key: "guess", text: "≈", tone: "soft", title: t("the session is guessed (matched by directory or window), so it may be wrong") });
    if (s.parse.status === "format_changed") {
      out.push({
        key: "format",
        text: t("⚠ format changed"),
        tone: "warn",
        title: t("{format} is missing fields: {missing}", { format: s.parse.format, missing: s.parse.missing.join(t(", ")) }),
      });
    }
    // 根（Commander）通常不是 crew 启动的、没有会话标记，「未定位」会常驻成噪音；原因只进悬停提示。
    if (s.parse.status === "not_located" && node.kind !== "root") out.push({ key: "nl", text: t("not located"), tone: "soft", title: s.parse.hint });
  }
  if (node.cycle) out.push({ key: "cycle", text: t("↺ cycle"), tone: "warn", title: t("Parent-child cycle, link cut") });
  return out;
}

function hover(node: FlowNode, t: TFn): string {
  const lines = [primary(node)];
  if (node.name !== null && node.name !== primary(node)) lines.push(t("instance: {name}", { name: node.name }));
  if (node.title !== null) lines.push(t("title: {title}", { title: node.title }));
  if (node.model !== null) {
    // 模型来源决定整句，而不是拼一个后缀：译员要能重排「（profile）」的位置。
    lines.push(
      t(node.modelSource === "session" ? "model: {model} (session)" : "model: {model} (profile)", {
        model: node.model,
      }),
    );
  }
  lines.push(
    t("status: {glyph} {text}", { glyph: STATUS_GLYPH[node.status], text: t(STATUS_KEY[node.status]) }) +
      (node.rawStatus !== null && node.rawStatus !== node.status ? t(" (hc: {raw})", { raw: node.rawStatus }) : ""),
  );
  lines.push([node.where, node.address].filter((p) => p !== null && p !== "").join(" · "));
  if (node.present === false) lines.push(t("terminal is gone"));
  for (const c of chips(node, t)) lines.push(t("{text}: {title}", { text: c.text, title: c.title }));
  if (node.kind === "root" && node.session?.parse.status === "not_located") lines.push(t("session not located: {hint}", { hint: node.session.parse.hint }));
  if (node.kind === "staff" && node.staff !== null) lines.push(t("click to open the staff detail"));
  return lines.join("\n");
}

/** 读屏用的消息摘要：「收 ← Commander ×3、发 → bob ×1」。 */
function messageSummary(flow: FlowGraph, address: string, label: (a: string) => string, t: TFn): string {
  return messagesOf(flow, address)
    .map((s) => t(s.dir === "in" ? "in ← {peer} ×{n}" : "out → {peer} ×{n}", { peer: label(s.peer), n: s.count }))
    .join(t(", "));
}

export const AGE_KEY: Record<FlowMessage["age"], Msg> = { hot: "within 90 s", warm: "within 10 min", cold: "over 10 min ago" };

export function messageTitle(m: FlowMessage, t: TFn, label: (a: string) => string = (a) => a): string {
  return t(["{from} → {to}: {n} message, last one {age} (counted in the {by}'s session)", "{from} → {to}: {n} messages, last one {age} (counted in the {by}'s session)"], {
    from: label(m.from),
    to: label(m.to),
    n: m.count,
    age: t(AGE_KEY[m.age]),
    by: t(m.seenBy === "sender" ? "sender" : "receiver"),
  });
}

// ---- 交互：焦点（悬停 / 键盘）与打开员工 ----

interface Interact {
  enter: (address: string) => void;
  leave: () => void;
  hold: () => void;
  open: (node: FlowNode) => void;
}

const InteractContext = createContext<Interact>({ enter: () => {}, leave: () => {}, hold: () => {}, open: () => {} });

interface StaffData extends Record<string, unknown> {
  node: FlowNode;
  summary: string;
}
interface LaneData extends Record<string, unknown> {
  alt: boolean;
}
interface TreeData extends Record<string, unknown> {
  lit: boolean;
  bends: Point[] | undefined;
}
interface MsgData extends Record<string, unknown> {
  m: DrawnMessage;
  title: string;
  /** 曲线和胶囊位置在画布层一起算（胶囊要互相避让，单条边自己算不出来）。 */
  curve: Curve;
  pill: Point;
}

type StaffNodeT = Node<StaffData, "staff">;
type LaneNodeT = Node<LaneData, "lane">;
type TreeEdgeT = Edge<TreeData, "tree">;
type MsgEdgeT = Edge<MsgData, "msg">;

/**
 * 端口：父子线走左右正中；消息线向右（或同列）从偏下的端口进出，向左从偏上的端口进出，
 * 两个方向不重合，也不和父子线重合。端口本身不可见、不可连。
 */
/**
 * 连接点：父子线从右侧中点出、左侧中点进；消息线用上下两排（`hi` 30%、`lo` 70%），避开父子线。
 * 位置和 app.css 的 `.port` 一致（1px 的点，居中压在节点边框上），同时写进节点的 `handles`：
 * 受控节点每次换对象，xyflow 都会丢掉量过的连接点，等重新测量才画线——悬停一变整图的线会闪一帧。
 * 直接给出位置，线就不依赖测量。
 */
const PORTS = [
  { id: "p-in", type: "target", position: Position.Left, at: 0.5, cls: "port" },
  { id: "p-out", type: "source", position: Position.Right, at: 0.5, cls: "port" },
  { id: "m-out-r", type: "source", position: Position.Right, at: 0.7, cls: "port lo" },
  { id: "m-in-l", type: "target", position: Position.Left, at: 0.7, cls: "port lo" },
  { id: "m-out-l", type: "source", position: Position.Left, at: 0.3, cls: "port hi" },
  { id: "m-in-r", type: "target", position: Position.Right, at: 0.3, cls: "port hi" },
  { id: "m-in-rl", type: "target", position: Position.Right, at: 0.7, cls: "port lo" },
] as const;

type PortId = (typeof PORTS)[number]["id"];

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
  const { node, summary } = data;
  const act = useContext(InteractContext);
  const clickable = node.kind === "staff" && node.staff !== null;
  const gone = node.present === false;
  const onKey = (event: KeyboardEvent) => {
    if (event.key === "Enter" || event.key === " ") {
      event.preventDefault();
      act.open(node);
    }
  };
  const tail = suffix(node);
  const title = gone ? t("terminal is gone") : node.kind === "root" ? (node.where ?? "") : (node.title ?? "");
  const model = gone || node.kind === "root" ? "" : (node.model ?? "");
  const fallback = title === "" && model === "" ? (node.agent ?? "") : "";
  const cls = ["node", node.kind, node.lit ? "lit" : "", gone ? "gone" : ""].filter((c) => c !== "").join(" ");
  const state = t(STATUS_KEY[node.status]);
  const label = clickable
    ? t("Open staff member {staff} ({state})", { staff: node.staff ?? "", state })
    : t("{name} ({state})", { name: primary(node), state });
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
      aria-label={summary === "" ? label : t("{label}. Messages: {summary}", { label, summary })}
      onClick={clickable ? () => act.open(node) : undefined}
      onKeyDown={clickable ? onKey : undefined}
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
        <span className="name">{primary(node)}</span>
        {tail !== "" ? <span className="tail">{tail}</span> : null}
        <span className="addr">{node.kind === "root" ? t("root {address}", { address: node.address }) : node.address}</span>
      </div>
      <div className="l2">
        <span className="sub">
          {title}
          {title !== "" && model !== "" ? " · " : ""}
          {model !== "" ? <span className="model">{model}</span> : null}
          {fallback !== "" ? <span className="model">{fallback}</span> : null}
        </span>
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
      className={data?.lit ? "edge tree lit" : "edge tree"}
      data-kind="parent"
      data-from={source}
      data-to={target}
      interactionWidth={0}
    />
  );
}

function MsgEdge({ data }: EdgeProps<MsgEdgeT>) {
  const act = useContext(InteractContext);
  if (data === undefined) return null;
  const { m, title, curve, pill } = data;
  const path = curvePath(curve);
  const width = { "--msg-w": m.width } as CSSProperties;
  const at = { "--x": `${pill.x}px`, "--y": `${pill.y}px` } as CSSProperties;
  return (
    <>
      <BaseEdge
        path={path}
        className={`edge msg ${m.age}`}
        style={width}
        markerEnd={`url(#flow-arrow-${m.age})`}
        data-kind="message"
        data-from={m.from}
        data-to={m.to}
        data-age={m.age}
        interactionWidth={0}
      />
      <EdgeLabelRenderer>
        <div
          className={`msg-pill nopan ${m.age}${m.dim ? " is-dim" : ""}`}
          style={at}
          title={title}
          aria-hidden="true"
          data-from={m.from}
          data-to={m.to}
          onMouseEnter={act.hold}
          onMouseLeave={act.leave}
        >
          {`×${m.count}`}
        </div>
      </EdgeLabelRenderer>
    </>
  );
}

const nodeTypes = { staff: StaffNode, lane: LaneNode };
const edgeTypes = { tree: TreeEdge, msg: MsgEdge };

/** 消息线用哪对端口：向右走下端口，向左走上端口，同列从右侧上端口绕到右侧下端口。 */
function msgHandles(a: { x: number } | undefined, b: { x: number } | undefined): { sourceHandle: PortId; targetHandle: PortId } {
  if (a === undefined || b === undefined || a.x === b.x) return { sourceHandle: "m-out-r", targetHandle: "m-in-rl" };
  return a.x < b.x ? { sourceHandle: "m-out-r", targetHandle: "m-in-l" } : { sourceHandle: "m-out-l", targetHandle: "m-in-r" };
}

/** 连接点在画布上的位置：和 xyflow 用 `portBounds` 算出来的端点一致（左边框外 0.5px、右边框外 0.5px）。 */
function portAt(pos: Point, id: PortId, W: number, H: number): { p: Point; side: Side } {
  const port = PORTS.find((q) => q.id === id) ?? PORTS[0];
  const left = port.position === Position.Left;
  return { p: { x: pos.x + (left ? -0.5 : W + 0.5), y: pos.y + H * port.at }, side: left ? "left" : "right" };
}

/** ×N 胶囊的估计尺寸（app.css `.msg-pill`：10.5px 等宽字、左右各 5px 内边距、1px 边框、14px 行高）。 */
function pillSize(count: number): { w: number; h: number } {
  return { w: 12 + 6.5 * `×${count}`.length, h: 16 };
}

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

function Legend({ flow, mode }: { flow: FlowGraph; mode: MessageMode }) {
  const t = useT();
  const statuses: Status[] = ["working", "blocked", "done", "idle"];
  const cls: Record<Status, string> = { working: "w", blocked: "b", done: "d", idle: "i" };
  // activity 出错时旧连线还留在图上，图例也要留着解释它们。
  const activity = flow.activity === "ok" || flow.messages.length > 0;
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
        <svg className="swatch" width={22} height={12} viewBox="0 0 22 12" aria-hidden="true">
          <rect className="gone-box" x={1} y={1} width={20} height={10} rx={2} />
        </svg>
        {t("terminal is gone")}
      </li>
      {activity ? (
        <>
          <li>
            <svg className="swatch" width={22} height={10} viewBox="0 0 22 10" aria-hidden="true">
              <path className="edge-msg-sample" d="M1,7 C8,7 14,3 21,3" />
            </svg>
            {t(mode === "hover" ? "messages (shown on node hover; number = count)" : mode === "off" ? "messages (hidden; see the list below the graph)" : "messages (number = count)")}
          </li>
          <li>
            <span className="chip-sample soft">≈</span>
            {t("session is guessed")}
          </li>
          <li>
            <span className="chip-sample warn">⚠</span>
            {t("format changed")}
          </li>
        </>
      ) : null}
    </ul>
  );
}

// ---- 画布 ----

export function FlowCanvas({ flow, shape, onOpenStaff, mode = "hover", fill = false }: FlowCanvasProps) {
  const t = useT();
  const [focus, setFocus] = useState<string | null>(null);
  const timer = useRef<number | null>(null);
  const clear = () => {
    if (timer.current !== null) window.clearTimeout(timer.current);
    timer.current = null;
  };
  useEffect(() => clear, []);

  const interact = useMemo<Interact>(
    () => ({
      enter: (address) => {
        clear();
        setFocus(address);
      },
      leave: () => {
        clear();
        timer.current = window.setTimeout(() => setFocus(null), LEAVE_MS);
      },
      hold: clear,
      open: (node) => {
        if (node.kind === "staff" && node.staff !== null) onOpenStaff(node.staff);
      },
    }),
    [onOpenStaff],
  );

  // 焦点节点在轮询之间消失了：放掉焦点，免得全图一直是淡的。
  const known = useMemo(() => new Set(flow.nodes.map((n) => n.address)), [flow.nodes]);
  const live = focus !== null && known.has(focus) ? focus : null;

  const labelOf = useMemo(() => {
    const byAddress = new Map(flow.nodes.map((n) => [n.address, primary(n)]));
    return (address: string) => byAddress.get(address) ?? address;
  }, [flow.nodes]);

  const near = useMemo(() => neighbours(flow, live), [flow, live]);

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
          data: { node: n, summary: messageSummary(flow, n.address, labelOf, t) },
          className: near !== null && !near.has(n.address) ? "is-dim" : near !== null && n.address === live ? "is-focus" : "",
          draggable: false,
          selectable: false,
          focusable: false,
        },
      ];
    });
    return [...lanes, ...staff];
  }, [flow, shape, near, live, labelOf, t]);

  const edges = useMemo<(TreeEdgeT | MsgEdgeT)[]>(() => {
    // 亮的边后画，压在暗的边上面；消息线最后画。
    const tree: TreeEdgeT[] = [...flow.links]
      .sort((a, b) => Number(a.lit) - Number(b.lit))
      .map((l) => ({
        id: `p:${l.from}>${l.to}`,
        type: "tree",
        source: l.from,
        target: l.to,
        sourceHandle: "p-out",
        targetHandle: "p-in",
        data: { lit: l.lit, bends: shape.bends.get(`${l.from}>${l.to}`) },
        // xyflow 默认念「Edge from t12j to t14m」：换成名字和关系。
        ariaLabel: t(l.lit ? "{from} → {to} (parent-child, active path)" : "{from} → {to} (parent-child)", {
          from: labelOf(l.from),
          to: labelOf(l.to),
        }),
        className: live !== null && l.from !== live && l.to !== live ? "is-dim" : "",
        selectable: false,
        focusable: false,
      }));
    const drawn = messageEdges(flow, live, mode).flatMap((m) => {
      const a = shape.pos.get(m.from);
      const b = shape.pos.get(m.to);
      if (a === undefined || b === undefined) return [];
      const handles = msgHandles(a, b);
      const s = portAt(a, handles.sourceHandle, shape.W, shape.H);
      const t = portAt(b, handles.targetHandle, shape.W, shape.H);
      // 同列（两端都在右侧）时曲线往右鼓出去，曲率加大，免得贴着节点边。
      const curve = msgCurve(s.p, s.side, t.p, t.side, s.side === t.side ? 0.6 : 0.3);
      return [{ m, handles, curve, key: `m:${m.from}>${m.to}`, ...pillSize(m.count) }];
    });
    // 胶囊按次数从多到少占位，次数相同时新的先占；节点是障碍。
    const obstacles: Box[] = [...shape.pos.values()].map((p) => ({ x: p.x, y: p.y, w: shape.W, h: shape.H }));
    const order = [...drawn].sort((p, q) => q.m.count - p.m.count || q.m.lastMs - p.m.lastMs || (p.key < q.key ? -1 : 1));
    const pills = placePills(order, obstacles);
    const msgs: MsgEdgeT[] = drawn.map(({ m, handles, curve, key }) => ({
      id: key,
      type: "msg",
      source: m.from,
      target: m.to,
      ...handles,
      data: { m, title: messageTitle(m, t, labelOf), curve, pill: pills.get(key) ?? curve.a },
      ariaLabel: messageTitle(m, t, labelOf),
      className: m.dim ? "is-dim" : "",
      selectable: false,
      focusable: false,
    }));
    return [...tree, ...msgs];
  }, [flow, shape, live, mode, labelOf, t]);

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
      <Legend flow={flow} mode={mode} />
      <svg className="flow-defs" width={0} height={0} aria-hidden="true" focusable="false">
        <defs>
          {(["cold", "warm", "hot"] as const).map((age) => (
            <marker
              key={age}
              id={`flow-arrow-${age}`}
              className={`arrow ${age}`}
              viewBox="0 0 8 8"
              refX={7}
              refY={4}
              markerWidth={8}
              markerHeight={8}
              markerUnits="userSpaceOnUse"
              orient="auto"
            >
              <path d="M0,0 L8,4 L0,8 z" />
            </marker>
          ))}
        </defs>
      </svg>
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
          proOptions={{ hideAttribution: false }}
          attributionPosition="bottom-left"
        >
          <AutoView {...view} />
          <Controls showInteractive={false} position="bottom-right" fitViewOptions={{ padding: 0.05, maxZoom: 1 }} />
        </ReactFlow>
      </div>
    </InteractContext.Provider>
  );
}
