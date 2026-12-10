// 协作图的画布：React Flow + 自定义节点与边（PLAN §4.16 视觉层）。
//
// 只接收 props（FlowGraph 和布局结果），不发请求、不引数据 hook。
// 画父子线和蓝色工作路径；悬停或键盘聚焦一个节点时，它和它的父、子节点保持不透明、其余变淡。
//
// CSP：节点坐标由 React Flow 写进 style（CSSOM，不受 CSP 拦截）；我们自己不用 style，
// 颜色、线型、动效都在 app.css 的 flow 段。
// 稳定句柄：`.node[data-address]`（员工另带 `data-staff`）、`.node.lit`、`.edge[data-kind][data-from][data-to]`。

import "@xyflow/react/dist/base.css";
import {
  BaseEdge,
  Handle,
  Panel,
  Position,
  ReactFlow,
  useInternalNode,
  useReactFlow,
  useViewport,
  type Edge,
  type EdgeProps,
  type Node,
  type NodeChangeset,
  type NodeHandle,
  type NodeProps,
} from "@xyflow/react";
import { Maximize, Pause, ZoomIn, ZoomOut } from "lucide-react";
import {
  createContext,
  useContext,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type KeyboardEvent,
  type ReactNode,
} from "react";
import {
  boundsWithPins,
  fitBounds,
  freeCurve,
  glideShape,
  refitKey,
  sCurve,
  shapeMoved,
  type EdgeStyle,
  type Pins,
  type FlowGraph,
  type FlowNode,
  type Shape,
  type Status,
} from "../model.ts";
import { primary, secondary, spoken, suffix } from "../label.ts";
import { rootName } from "../../naming.ts";
import { doingLine } from "../../doing.ts";
import type { Msg } from "../../i18n/core";
import { useT, type TFn } from "../../i18n/I18nProvider";
import { StatusGlyph } from "../../widgets/statusGlyph.tsx";
import { Hint } from "../../widgets/Tooltip.tsx";
import { AgentIcon } from "../../widgets/agentIcon.tsx";
import { agentIconOf, type AgentIconKey } from "../../widgets/agentIcon.ts";
import { formatDuration, nodeWork, type WorkShown } from "../workTime.ts";
import { useSecond } from "../useSecond.ts";

/** 节点尺寸：布局按它摆位置。 */
export const NODE_W = 288;
export const NODE_H = 58;

/** 状态一定和图标一起出现，不只靠颜色（同左栏实例树，图标在 `widgets/statusGlyph.tsx`）。 */
export const STATUS_KEY: Record<Status, Msg> = {
  working: "working",
  idle: "idle",
  blocked: "blocked",
  done: "done",
  starting: "Starting",
};

export interface FlowCanvasProps {
  flow: FlowGraph;
  shape: Shape;
  /** 连线的画法：树是 S 形曲线；环形（`free`）按两个节点的相对位置画曲线。 */
  edgeStyle: EdgeStyle;
  /** 拖过的节点（地址 → 左上角），盖过布局给的位置。 */
  pins: Pins;
  /** 松手后的位置表（不含正在拖的那一下）：重铺视口时按布局加上它们的范围铺（评审 P1-1）。 */
  fitPins: Pins;
  /** 位置表被整张换掉（切布局、复位）时加一：视口重铺。松手不加，视口不动（#436）。 */
  fitEpoch: number;
  /** 拖动中（`done` 为假）与松手时（为真）的新位置表。 */
  onPin: (pins: Pins, done: boolean) => void;
  /** 根节点的目录（地址 → 目录）：根节点显示「title · 所在目录」（用户 2026-12-02）。 */
  rootDirs: ReadonlyMap<string, string>;
  /** 根节点的主名（地址 → title）：根节点显示「title · 所在目录」（用户 2026-12-02）。 */
  rootTitles: ReadonlyMap<string, string>;
  /** 员工名 → 档案里的 agent：hc 还没认出 agent（启动中）时标志按它画（`agentIconOf`，同左栏）。 */
  staffAgents: ReadonlyMap<string, string>;
  /** 点节点打开它的终端（PLAN §4.23）；员工和根（Commander）都一样，终端已经不在的节点不可点。 */
  onOpenTerminal: (address: string) => void;
  /** 右键 / 菜单键节点：交给页面弹同一个菜单（PLAN §4.8）；画布自己不发请求。 */
  onMenu: (node: FlowNode, x: number, y: number) => void;
}

/** 画布四周的留白（屏幕像素）。右边另留出缩放按钮的宽度，按钮不压最右一列节点。 */
const PAD = 16;
const CONTROLS_W = 44;

const MIN_ZOOM = 0.2;
const MAX_ZOOM = 2;

/**
 * 右下角的缩放按钮。不用 `@xyflow/react` 的 `Controls`：它把同一句同时写进 `aria-label` 和原生
 * `title`，绕过统一的提示组件（用户 2026-12-09，`widgets/Tooltip.tsx`）。行为照搬它：到上 / 下限时
 * 对应按钮变灰，「适合视图」用同一组 fitView 参数。尺寸与它一致（26px 一格），`CONTROLS_W` /
 * `CONTROLS_H` 照旧。
 */
function ZoomButtons() {
  const t = useT();
  const { zoomIn, zoomOut, fitView } = useReactFlow();
  const { zoom } = useViewport();
  const buttons = [
    { key: "in", label: t("Zoom in"), icon: <ZoomIn size={13} aria-hidden="true" />, disabled: zoom >= MAX_ZOOM, run: () => void zoomIn() },
    { key: "out", label: t("Zoom out"), icon: <ZoomOut size={13} aria-hidden="true" />, disabled: zoom <= MIN_ZOOM, run: () => void zoomOut() },
    { key: "fit", label: t("Fit view"), icon: <Maximize size={13} aria-hidden="true" />, disabled: false, run: () => void fitView({ padding: 0.05, maxZoom: 1 }) },
  ];
  return (
    <Panel position="bottom-right" className="flow-zoom" role="group" aria-label={t("Canvas zoom")}>
      {buttons.map((b) => (
        <Hint key={b.key} label={b.label} side="left">
          <button type="button" data-zoom={b.key} aria-label={b.label} disabled={b.disabled} onClick={b.run}>
            {b.icon}
          </button>
        </Hint>
      ))}
    </Panel>
  );
}

// ---- 节点内容 ----

// 节点上的名字由 `../label.ts` 的纯函数决定（DESIGN 第 24 条）：正文不出现地址。

/** 什么名字都没有的终端（例如已经不在的父终端）：正文写「未命名」（地址不显示，用户 2026-12-09：内部信息）。 */
function nameOf(node: FlowNode, t: TFn): string {
  return spoken(node) ?? t("(unnamed)");
}

interface Chip {
  key: string;
  text: string;
  tone: "warn" | "soft";
  /** 悬停提示：这个记号是什么意思。 */
  hint: string;
}

/** 节点第二行右侧的小标记：`↺ 环`。 */
function chips(node: FlowNode, t: TFn): Chip[] {
  const out: Chip[] = [];
  if (node.cycle) out.push({ key: "cycle", text: t("↺ cycle"), tone: "warn", hint: t("Parent-child cycle, link cut") });
  return out;
}

// ---- 工作时长（PLAN §4.38.5）----

// 按节点自己的状态算（`shown`：hc 原词过了已读轮次，未看的完成显示时长、看过的空闲不显示），不按 `lit`：
// Commander 因下级在工作而亮起时没有时长。
// 静止的（受阻、完成、出错）不订阅秒表，只有正在走的那块每秒重渲染，图的其余部分不动。

function workText(shown: WorkShown, t: TFn): string {
  const d = formatDuration(shown.ms);
  return t(d.msg, d.params);
}

function WorkSpan({ shown }: { shown: WorkShown }) {
  const t = useT();
  return (
    <span className="work" data-work={shown.kind}>
      {shown.kind === "paused" ? <Pause className="work-icon" size={10} aria-hidden="true" /> : null}
      {workText(shown, t)}
    </span>
  );
}

function LiveWork({ node }: { node: FlowNode }) {
  const now = useSecond();
  const shown = nodeWork(node, now);
  return shown === null ? null : <WorkSpan shown={shown} />;
}

function WorkTime({ node }: { node: FlowNode }) {
  if (node.work === null) return null;
  if (node.shown === "working" && !node.waiting) return <LiveWork node={node} />;
  const shown = nodeWork(node, 0);
  return shown === null ? null : <WorkSpan shown={shown} />;
}

/**
 * 读屏念的时长：只念静止的（受阻、完成、出错）；走秒的每秒变，写进 aria-label 会一直打扰读屏（PLAN §4.38.5）。
 */
function workSpoken(node: FlowNode, t: TFn): string | null {
  if (node.shown === "working") return null;
  const shown = nodeWork(node, 0);
  if (shown === null) return null;
  const time = workText(shown, t);
  return shown.kind === "paused" ? t("worked {time} before it blocked", { time }) : t("worked {time}", { time });
}

/**
 * 一行放不下时右端渐变淡出（同左栏 `shell/Instances.tsx` 的 `FadeLine`，共用 app.css 的 `.fade` / `.faded`）：
 * 每次渲染后和尺寸变化时都量一次，真放不下才挂掩码。
 */
function FadeText({ className, children }: { className: string; children: ReactNode }) {
  const ref = useRef<HTMLSpanElement | null>(null);
  const [overflowing, setOverflowing] = useState(false);
  const measure = () => {
    const el = ref.current;
    if (el !== null) setOverflowing(el.scrollWidth > el.clientWidth + 1);
  };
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

// ---- 交互：焦点（悬停 / 键盘）与打开终端 ----

interface Interact {
  /** 刚拖完：松手那一下的 click 不算「打开终端」。 */
  dragged: () => boolean;
  enter: (address: string) => void;
  leave: () => void;
  open: (node: FlowNode) => void;
  menu: (node: FlowNode, x: number, y: number) => void;
}

const InteractContext = createContext<Interact>({
  dragged: () => false,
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
  /** 标志画哪个 agent：hc 认出的优先，否则档案里的；都认不出为 `null`（只画底色）。 */
  icon: AgentIconKey | null;
}
interface TreeData extends Record<string, unknown> {
  lit: boolean;
  style: EdgeStyle;
}

type StaffNodeT = Node<StaffData, "staff">;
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
  const { node, root, rootTitle, icon } = data;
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
  // 第二行优先写「在干什么」（crew.doing，PLAN §4.33），放不下时右端淡出。
  const doing = gone ? null : doingLine(node.doing);
  const cls = ["node", node.kind, node.lit ? "lit" : "", gone ? "gone" : ""].filter((c) => c !== "").join(" ");
  // 等待（自己空闲 / 完成、下级在干活）：蓝色、写「等待中」、不计时；卡片本身不围蓝（用户 2026-12-10）。
  // 图标与词条优先用三处共用的状态快照（`node.stateName` / `stateLabel`，`App` 的 `instanceStatus`）：
  // 左栏、面板标题栏、这里逐字一致，蓝和绿同一帧切换（用户 2026-12-10）。
  const shownStatus = node.waiting ? "waiting" : node.status;
  const state = node.waiting ? t("waiting") : t(STATUS_KEY[node.status]);
  // 胶囊写 hc 的原词：`error` 画成受阻的颜色（同左栏），字照写「出错」。
  const stateWord = node.stateLabel === null ? (node.rawStatus === "error" ? t("error") : state) : t(node.stateLabel);
  const stateName = node.stateName ?? (node.waiting ? "waiting" : node.status);
  const worked = gone ? null : workSpoken(node, t);
  const label0 = clickable
    ? t("Open the terminal of {name} ({state})", { name: nameOf(node, t), state })
    : t("{name} ({state})", { name: nameOf(node, t), state });
  const label = worked === null ? label0 : t("{label}, {worked}", { label: label0, worked });
  return (
    <div
      className={cls}
      data-address={node.address}
      data-staff={node.staff ?? undefined}
      data-kind={node.kind}
      data-status={shownStatus}
      data-raw={node.rawStatus ?? undefined}
      tabIndex={0}
      role={clickable ? "link" : "group"}
      aria-label={label}
      onClick={clickable ? () => (act.dragged() ? undefined : act.open(node)) : undefined}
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
      {/* agent 标志 + 状态环（环在 app.css 的 .badge::before，只在工作中旋转着色；标志框本身不按状态上色）。 */}
      <span className="badge" aria-hidden="true">
        <AgentIcon agent={icon} size={18} />
      </span>
      <div className="l1">
        <span className="name">{main ?? primary(node) ?? t("(unnamed)")}</span>
        {tail !== "" ? <span className="tail">{tail}</span> : null}
        {node.kind === "root" ? <span className="kind">{t("root")}</span> : null}
        <span className="state" aria-hidden="true">
          {/* 等待中与左栏、面板标题栏同一个字形（`StatusGlyph` 的 waiting：静止的蓝点，用户 2026-12-10）；
              有共用快照时直接用它给的图标名，三处连认不出的状态词都一致。 */}
          <StatusGlyph name={stateName} size={9} />
          {stateWord}
        </span>
      </div>
      <div className="l2">
        {doing !== null ? (
          <FadeText className="sub doing">{doing}</FadeText>
        ) : (
          <span className="sub">
            {title}
            {title !== "" && model !== "" ? " · " : ""}
            {model !== "" ? <span className="model">{model}</span> : null}
            {fallback !== "" ? <span className="model">{fallback}</span> : null}
          </span>
        )}
        {chips(node, t).map((c) => (
          <Hint key={c.key} label={c.hint}>
            <span className={`chip ${c.tone}`} data-mark={c.key} role="img" aria-label={c.hint}>
              {c.text}
            </span>
          </Hint>
        ))}
        {gone ? null : <WorkTime node={node} />}
      </div>
    </div>
  );
}

function TreeEdge({ source, target, sourceX, sourceY, targetX, targetY, data }: EdgeProps<TreeEdgeT>) {
  // 环形：按两个节点此刻的盒子（拖动中也跟着）画，不走固定的左右端口。
  const a = useInternalNode(source);
  const b = useInternalNode(target);
  const boxOf = (n: typeof a) =>
    n === undefined
      ? null
      : { x: n.internals.positionAbsolute.x, y: n.internals.positionAbsolute.y, w: n.measured.width ?? n.width ?? 0, h: n.measured.height ?? n.height ?? 0 };
  const from = boxOf(a);
  const to = boxOf(b);
  const path =
    data?.style === "free" && from !== null && to !== null
      ? freeCurve(from, to)
      : sCurve({ x: sourceX, y: sourceY }, { x: targetX, y: targetY });
  return (
    <BaseEdge
      path={path}
      className={data?.lit ? "edge tree lit" : "edge tree"}
      data-kind="report"
      data-from={source}
      data-to={target}
      interactionWidth={0}
    />
  );
}

const nodeTypes = { staff: StaffNode };
const edgeTypes = { tree: TreeEdge };

/** 视口的边距与缩放范围：不放大到超过 1 倍（字不会糊）。普通与全屏共用同一套。 */
const VIEW_OPT = { margin: PAD, reserve: CONTROLS_W, minZoom: MIN_ZOOM, maxZoom: 1 };
/** 右下角缩放按钮占的高度（3 个按钮 + 边框 + 8px 外边距）：小图只碰到一侧时不必让位。 */
const CONTROLS_H = 96;

/**
 * `refitKey` 变了才重设视口：轮询、松手都不会把用户平移、缩放过的视图弹回去（#436）。
 * 视口由 `fitBounds` 按容器尺寸算好传进来，窗口、分屏、布局变化、复位都会重设。
 */
function AutoView({ refit, view }: { refit: string; view: { x: number; y: number; zoom: number } }) {
  const { setViewport } = useReactFlow();
  const viewRef = useRef(view);
  viewRef.current = view;
  useEffect(() => {
    void setViewport(viewRef.current);
  }, [setViewport, refit]);
  return null;
}

// ---- 重排过渡（借 magpie 路由页的 FLIP）----

/** 节点从旧位置滑到新位置的时长；边每帧跟着节点重算（React Flow 按节点坐标画边，只给节点加 CSS 过渡边会脱节）。 */
const GLIDE_MS = 260;
const easeOut = (k: number) => 1 - (1 - k) ** 3;
const reducedMotion = () => globalThis.matchMedia?.("(prefers-reduced-motion: reduce)").matches === true;

/**
 * 画在屏幕上的布局：实例增减让 dagre 重排时，节点在 `GLIDE_MS` 里滑过去，而不是一下跳到新位置。
 * 只在真有节点挪动时排帧，滑完就停；途中又来新布局，从当前画着的位置接着滑。减少动态时直接到位。
 */
function useGlide(shape: Shape): Shape {
  const [drawn, setDrawn] = useState(shape);
  const drawnRef = useRef(shape);
  useEffect(() => {
    const from = drawnRef.current;
    const show = (next: Shape) => {
      drawnRef.current = next;
      setDrawn(next);
    };
    if (from === shape) return;
    if (!shapeMoved(from, shape) || reducedMotion()) {
      show(shape);
      return;
    }
    let frame = 0;
    const t0 = performance.now();
    const step = (now: number) => {
      const k = Math.min(1, (now - t0) / GLIDE_MS);
      show(glideShape(from, shape, easeOut(k)));
      if (k < 1) frame = requestAnimationFrame(step);
    };
    frame = requestAnimationFrame(step);
    return () => cancelAnimationFrame(frame);
  }, [shape]);
  return drawn;
}

// ---- 图例 ----

/** 图例（页头左边，由 `FlowPage` 摆）：状态都带图标，不只靠颜色。 */
export function Legend() {
  const t = useT();
  const statuses: Status[] = ["working", "blocked", "done", "starting", "idle"];
  const cls: Record<Status, string> = { working: "w", blocked: "b", done: "d", starting: "s", idle: "i" };
  return (
    <ul className="flow-legend" aria-label={t("Legend")}>
      {statuses.map((s) => (
        <li key={s}>
          <span className={`st ${cls[s]}`}>
            <StatusGlyph name={s} />
          </span>
          {t(STATUS_KEY[s])}
        </li>
      ))}
      <li>
        <span className="st w">
          <StatusGlyph name="waiting" />
        </span>
        {t("waiting")}
      </li>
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
    </ul>
  );
}

// ---- 画布 ----

export function FlowCanvas({ flow, shape, edgeStyle, pins, fitPins, fitEpoch, onPin, rootDirs, rootTitles, staffAgents, onOpenTerminal, onMenu }: FlowCanvasProps) {
  const t = useT();
  // 节点与边按画着的布局（重排时在滑）；视口按目标布局算，滑动时不跟着抖。
  const drawn = useGlide(shape);
  const [focus, setFocus] = useState<string | null>(null);
  // 拖动（#296 demo）：拖动中位置进 `pins`，松手写盘；松手后紧跟的那次 click 不开终端。
  const draggedAt = useRef(0);
  const pinsRef = useRef(pins);
  pinsRef.current = pins;
  const onNodesChange = (changes: NodeChangeset<StaffNodeT>) => {
    let next: Map<string, { x: number; y: number }> | null = null;
    let done = false;
    for (const c of changes.getByType("position")) {
      if (c.position !== undefined) {
        next ??= new Map(pinsRef.current);
        next.set(c.id, { x: Math.round(c.position.x), y: Math.round(c.position.y) });
      }
      if (c.dragging === false) done = true;
    }
    if (next !== null) onPin(next, done);
    else if (done) onPin(pinsRef.current, true);
  };

  const interact = useMemo<Interact>(
    () => ({
      dragged: () => performance.now() - draggedAt.current < 250,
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

  const nodes = useMemo<StaffNodeT[]>(() => {
    const ports = portBounds(drawn.W, drawn.H);
    const staff: StaffNodeT[] = flow.nodes.flatMap((n) => {
      const p = pins.get(n.address) ?? drawn.pos.get(n.address);
      if (p === undefined) return [];
      return [
        {
          id: n.address,
          type: "staff",
          position: p,
          width: drawn.W,
          height: drawn.H,
          handles: ports,
          data: {
            node: n,
            root: rootDirs.get(n.address) ?? null,
            rootTitle: rootTitles.get(n.address) ?? null,
            icon: agentIconOf(n.agent, n.staff === null ? null : staffAgents.get(n.staff)),
          },
          className: near !== null && !near.has(n.address) ? "is-dim" : near !== null && n.address === live ? "is-focus" : "",
          draggable: true,
          selectable: false,
          focusable: false,
        },
      ];
    });
    return staff;
  }, [flow, drawn, pins, near, live, rootDirs, rootTitles, staffAgents]);

  const edges = useMemo<TreeEdgeT[]>(() => {
    // 亮的边后画，压在暗的边上面。
    return [...flow.links].sort((a, b) => Number(a.lit) - Number(b.lit)).map((l) => ({
      id: `p:${l.from}>${l.to}`,
      type: "tree",
      source: l.from,
      target: l.to,
      sourceHandle: "p-out",
      targetHandle: "p-in",
      data: { lit: l.lit, style: edgeStyle },
      // xyflow 默认念「Edge from t12j to t14m」：换成名字和关系。
      ariaLabel: t(l.lit ? "{to} reports to {from} (active path)" : "{to} reports to {from}", {
        from: labelOf(l.from),
        to: labelOf(l.to),
      }),
      className: live !== null && l.from !== live && l.to !== live ? "is-dim" : "",
      selectable: false,
      focusable: false,
    }));
  }, [flow, edgeStyle, live, labelOf, t]);

  // 画布始终占满 .flow-graph 剩下的高度（CSS flex），视口按容器尺寸算：节点少时居中且不放大，
  // 节点多时缩小到放得下，再靠滚轮缩放、拖动平移。普通视图和全屏共用这一套（用户 2026-12-08）。
  const boxRef = useRef<HTMLDivElement>(null);
  const [boxW, setBoxW] = useState(0);
  const [boxH, setBoxH] = useState(0);
  useEffect(() => {
    const box = boxRef.current;
    if (box === null) return;
    const measure = () => {
      const w = Math.floor(box.clientWidth);
      const h = Math.floor(box.clientHeight);
      // 标签页隐藏时尺寸是 0：不要用 0 覆盖上一次的尺寸，否则 AutoView 会把用户缩放、
      // 平移过的视图弹回默认值（切到终端再切回来就丢视图）。
      if (w === 0 || h === 0) return;
      setBoxW(w);
      setBoxH(h);
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(box);
    return () => observer.disconnect();
  }, []);
  // 铺满面板的视口：先按“右侧给缩放按钮留位”算，再看画布右下角是否真的会压住按钮。
  // 单节点、小图居中时碰不到右下角，就不扣这 44px（扣了会把窄面板里的字缩得太小）。
  // 范围含拖过的节点（评审 P1-1）：只认松手后的位置；只在 `refitKey` 变了时套用，松手不重铺（#436）。
  const bounds = boundsWithPins(shape, fitPins);
  const candidate =
    boxW > 0 && boxH > 0 ? fitBounds({ w: boxW, h: boxH }, bounds, { ...VIEW_OPT, reserve: 0 }) : null;
  const candidateRight = candidate === null ? 0 : candidate.x + (bounds.x + bounds.w) * candidate.zoom;
  const candidateBottom = candidate === null ? 0 : candidate.y + (bounds.y + bounds.h) * candidate.zoom;
  const clearsControls =
    candidate !== null && (candidateRight <= boxW - CONTROLS_W || candidateBottom <= boxH - CONTROLS_H);
  const view =
    candidate === null
      ? { x: PAD, y: PAD, zoom: 1 }
      : clearsControls
        ? candidate
        : fitBounds({ w: boxW, h: boxH }, bounds, VIEW_OPT);
  const refit = refitKey({ w: boxW, h: boxH }, shape, fitEpoch);

  return (
    <InteractContext.Provider value={interact}>
      <div
        ref={boxRef}
        className={`flow-rf ${shape.layout}${live !== null ? " has-focus" : ""}`}
        role="group"
        aria-label={t(["Team flow: {n} node", "Team flow: {n} nodes"], { n: flow.nodes.length })}
      >
        <ReactFlow
          nodes={nodes}
          edges={edges}
          nodeTypes={nodeTypes}
          edgeTypes={edgeTypes}
          defaultViewport={view}
          minZoom={MIN_ZOOM}
          maxZoom={MAX_ZOOM}
          nodesDraggable
          nodeDragThreshold={4}
          onNodesChange={onNodesChange}
          onNodeDragStop={() => {
            draggedAt.current = performance.now();
          }}
          nodesConnectable={false}
          nodesFocusable={false}
          edgesFocusable={false}
          elementsSelectable={false}
          disableKeyboardA11y
          zoomOnScroll
          zoomOnDoubleClick={false}
          panOnScroll={false}
          preventScrolling
          proOptions={{ hideAttribution: true }}
        >
          <AutoView refit={refit} view={view} />
          <ZoomButtons />
        </ReactFlow>
      </div>
    </InteractContext.Provider>
  );
}
