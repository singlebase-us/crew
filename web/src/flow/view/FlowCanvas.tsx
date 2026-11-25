// 协作图的 SVG：图例、节点、父子边、消息连线（PLAN §4.16 视觉层）。
//
// 只接收 props（FlowGraph 和布局结果），不发请求、不引数据 hook。
// 坐标一律用 SVG 属性，颜色、线型、动效全在 app.css 的 flow 段（CSP：不用 style={{}}）。
// 稳定句柄：`.node[data-address]`（员工另带 `data-staff`）、`.node.lit`、`.edge[data-from][data-to]`。
//
// SVG 的 <text> 没有 text-overflow，长名字在这里按估算宽度截断，全文放进 <title> 悬停提示。

import type { KeyboardEvent } from "react";
import type { FlowGraph, FlowMessage, FlowNode, Shape, Status } from "../model.ts";

/** 节点尺寸：布局按它摆位置（阶段布局列多时会收窄成 `shape.W`）。 */
export const NODE_W = 216;
export const NODE_H = 46;

/** 状态一定和字形一起出现，不只靠颜色（同左栏实例树）。 */
export const STATUS_GLYPH: Record<Status, string> = { working: "●", idle: "◐", blocked: "▲", done: "✓" };
export const STATUS_TEXT: Record<Status, string> = { working: "工作中", idle: "空闲", blocked: "受阻", done: "完成" };

export interface FlowCanvasProps {
  flow: FlowGraph;
  shape: Shape;
  onOpenStaff: (staff: string) => void;
}

// ---- 文字宽度（字体、字号、字重与 app.css 的 flow 段一致）----
//
// 用离屏 canvas 的 measureText 按字量宽：同步、不读布局、不碰 DOM 样式，粗体和大写也量得准。
// 没有 canvas 时（单元测试环境）退回估算，估算按字形宽窄分档并对粗体加宽，宁可早截断。

interface Face {
  weight: number;
  px: number;
  mono: boolean;
}

const NAME: Face = { weight: 600, px: 13, mono: false };
const NAME_ROOT: Face = { weight: 500, px: 13, mono: false };
const SUB: Face = { weight: 400, px: 11.5, mono: false };
const MONO: Face = { weight: 400, px: 11, mono: true };
const CHIP: Face = { weight: 400, px: 10.5, mono: false };
const PILL: Face = { weight: 400, px: 10.5, mono: true };
const MARK: Face = { weight: 400, px: 11, mono: false };

function isWide(ch: string): boolean {
  const c = ch.codePointAt(0) ?? 0;
  return c >= 0x2e80 || (c >= 0x2600 && c <= 0x27bf);
}

function guess(ch: string, f: Face): number {
  if (isWide(ch)) return f.px;
  if (f.mono) return f.px * 0.6;
  const em = /[MWmw@%]/.test(ch) ? 0.92 : /[A-Z0-9#&]/.test(ch) ? 0.72 : /[ijlI.,:;'|!]/.test(ch) ? 0.32 : 0.58;
  return f.px * em * (f.weight >= 600 ? 1.08 : 1);
}

let pen: CanvasRenderingContext2D | null | undefined;
const families = { ui: "", mono: "" };
const charWidth = new Map<string, number>();

function canvas(): CanvasRenderingContext2D | null {
  if (pen !== undefined) return pen;
  pen = null;
  if (typeof document === "undefined") return pen;
  const css = getComputedStyle(document.documentElement);
  families.ui = css.getPropertyValue("--ui").trim();
  families.mono = css.getPropertyValue("--mono").trim();
  if (families.ui === "" || families.mono === "") return pen;
  pen = document.createElement("canvas").getContext("2d");
  return pen;
}

function charW(ch: string, f: Face): number {
  const key = `${f.weight}/${f.px}/${f.mono ? "m" : "u"}/${ch}`;
  const known = charWidth.get(key);
  if (known !== undefined) return known;
  const ctx = canvas();
  let w = guess(ch, f);
  if (ctx !== null) {
    ctx.font = `${f.weight} ${f.px}px ${f.mono ? families.mono : families.ui}`;
    w = ctx.measureText(ch).width;
  }
  charWidth.set(key, w);
  return w;
}

/** 逐字量宽再求和（不算字距调整），乘 1.03 留出余量。 */
function widthOf(text: string, f: Face): number {
  let w = 0;
  for (const ch of text) w += charW(ch, f);
  return w * 1.03;
}

/** 截到 `max` 像素以内，截断时末尾加「…」。 */
function fit(text: string, max: number, f: Face): string {
  if (widthOf(text, f) <= max) return text;
  let out = "";
  let w = charW("…", f);
  for (const ch of text) {
    const cw = charW(ch, f) * 1.03;
    if (w + cw > max) break;
    out += ch;
    w += cw;
  }
  return out === "" ? "" : `${out}…`;
}

// ---- 节点内容 ----

function primary(node: FlowNode): string {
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
function chips(node: FlowNode): Chip[] {
  const out: Chip[] = [];
  const s = node.session;
  if (s !== null) {
    if (s.location.match === "guess") out.push({ key: "guess", text: "≈", tone: "soft", title: "会话是推测的（按目录或窗口匹配），不一定准" });
    if (s.parse.status === "format_changed") {
      out.push({ key: "format", text: "⚠ 格式已变化", tone: "warn", title: `${s.parse.format} 缺字段：${s.parse.missing.join("、")}` });
    }
    // 根（Commander）通常不是 crew 启动的、没有会话标记，「未定位」会常驻成噪音；原因只进悬停提示。
    if (s.parse.status === "not_located" && node.kind !== "root") out.push({ key: "nl", text: "未定位", tone: "soft", title: s.parse.hint });
  }
  if (node.cycle) out.push({ key: "cycle", text: "↺ 环", tone: "warn", title: "父子关系成环，已断开" });
  return out;
}

function hover(node: FlowNode): string {
  const lines = [primary(node)];
  if (node.name !== null && node.name !== primary(node)) lines.push(`实例：${node.name}`);
  if (node.title !== null) lines.push(`头衔：${node.title}`);
  if (node.model !== null) lines.push(`模型：${node.model}${node.modelSource === "session" ? "（会话）" : "（profile）"}`);
  lines.push(`状态：${STATUS_GLYPH[node.status]} ${STATUS_TEXT[node.status]}${node.rawStatus !== null && node.rawStatus !== node.status ? `（hc: ${node.rawStatus}）` : ""}`);
  lines.push([node.where, node.address].filter((p) => p !== null && p !== "").join(" · "));
  if (node.present === false) lines.push("终端已不在");
  for (const c of chips(node)) lines.push(`${c.text}：${c.title}`);
  if (node.kind === "root" && node.session?.parse.status === "not_located") lines.push(`会话未定位：${node.session.parse.hint}`);
  if (node.kind === "staff" && node.staff !== null) lines.push("点击打开员工详情");
  return lines.join("\n");
}

function NodeBox({ node, x, y, W, onOpen }: { node: FlowNode; x: number; y: number; W: number; onOpen: (node: FlowNode) => void }) {
  const H = NODE_H;
  const clickable = node.kind === "staff" && node.staff !== null;
  const gone = node.present === false;
  const onKey = (event: KeyboardEvent) => {
    if (event.key === "Enter" || event.key === " ") {
      event.preventDefault();
      onOpen(node);
    }
  };

  // 第一行：字形 名字 [实例后缀] ……… 地址
  const addrText = node.kind === "root" ? `根 ${node.address}` : node.address;
  const showAddr = W >= 150;
  const addrW = showAddr ? widthOf(addrText, MONO) + 10 : 0;
  const line1Room = W - 26 - 8 - addrW;
  const face = node.kind === "root" ? NAME_ROOT : NAME;
  const name = fit(primary(node), line1Room, face);
  const nameW = widthOf(name, face) + widthOf(" ", SUB);
  const rest = line1Room - nameW;
  const tail = suffix(node);
  const tailText = tail === "" || rest < 40 ? "" : fit(tail, rest, SUB);

  // 第二行：头衔 · 模型（根：位置）……… 标记
  const marks = chips(node);
  const chipW = marks.map((c) => widthOf(c.text, CHIP) + 10);
  const chipsW = chipW.reduce((a, b) => a + b + 4, 0);
  let subRoom = W - 12 - 8 - chipsW;
  const title = gone ? "终端已不在" : node.kind === "root" ? (node.where ?? "") : (node.title ?? "");
  const model = gone || node.kind === "root" ? "" : (node.model ?? "");
  const titleText = fit(title, subRoom, SUB);
  subRoom -= widthOf(titleText, SUB);
  const sepW = titleText !== "" ? widthOf(" · ", SUB) : 0;
  const modelText = model === "" || subRoom - sepW < 30 ? "" : fit(model, subRoom - sepW, MONO);
  const sep = titleText !== "" && modelText !== "" ? " · " : "";
  const fallback = titleText === "" && modelText === "" ? (node.agent ?? "") : "";

  let chipX = W - 8;
  const placed = marks.map((c, i) => {
    const w = chipW[i] ?? 0;
    chipX -= w;
    const at = chipX;
    chipX -= 4;
    return { ...c, x: at, w };
  });

  const cls = ["node", node.kind, node.lit ? "lit" : "", gone ? "gone" : ""].filter((c) => c !== "").join(" ");
  return (
    <g
      className={cls}
      data-address={node.address}
      data-staff={node.staff ?? undefined}
      data-kind={node.kind}
      data-status={node.status}
      transform={`translate(${x},${y})`}
      tabIndex={clickable ? 0 : undefined}
      role={clickable ? "link" : "img"}
      aria-label={clickable ? `打开员工 ${node.staff}（${STATUS_TEXT[node.status]}）` : `${primary(node)}（${STATUS_TEXT[node.status]}）`}
      onClick={clickable ? () => onOpen(node) : undefined}
      onKeyDown={clickable ? onKey : undefined}
    >
      <title>{hover(node)}</title>
      <rect className="box" x={0.5} y={0.5} width={W - 1} height={H - 1} rx={5} />
      <rect className="rail" x={3} y={7} width={3} height={H - 14} rx={1.5} />
      <text className="glyph" x={12} y={19}>
        {STATUS_GLYPH[node.status]}
      </text>
      <text className="name" x={26} y={19}>
        {name}
        {tailText !== "" ? <tspan className="tail">{` ${tailText}`}</tspan> : null}
      </text>
      {showAddr ? (
        <text className="addr" x={W - 8} y={19} textAnchor="end">
          {addrText}
        </text>
      ) : null}
      <text className="sub" x={12} y={36}>
        {titleText}
        {sep}
        {modelText !== "" ? <tspan className="model">{modelText}</tspan> : null}
        {fallback !== "" ? <tspan className="model">{fallback}</tspan> : null}
      </text>
      {placed.map((c) => (
        <g key={c.key} className={`chip ${c.tone}`} data-mark={c.key}>
          <title>{c.title}</title>
          <rect x={c.x} y={27} width={c.w} height={14} rx={3} />
          <text x={c.x + c.w / 2} y={37.5} textAnchor="middle">
            {c.text}
          </text>
        </g>
      ))}
    </g>
  );
}

// ---- 连线 ----
//
// 默认走三次贝塞尔。跨过中间列时，曲线可能从中间的节点下面穿过、被盖住（阶段布局同一行跨列最常见）。
// 这时改走「通道」：在两列之间的空隙里拐弯，沿上下两行节点之间的缝横穿过去，再拐回终点。

interface Box {
  address: string;
  x: number;
  y: number;
  w: number;
  h: number;
}

interface Pt {
  x: number;
  y: number;
}

interface Route {
  d: string;
  /** 次数胶囊的候选中心：沿路径取样，离路径中点近的在前。 */
  spots: Pt[];
  /** 路径最右端、最上端、最下端，画布按需加宽、加高用（首行上方的通道会走到 y < 0）。 */
  reach: number;
  top: number;
  bottom: number;
}

/** 三次贝塞尔上的点。 */
function at3(p: number[], t: number): { x: number; y: number } {
  const [x0 = 0, y0 = 0, x1 = 0, y1 = 0, x2 = 0, y2 = 0, x3 = 0, y3 = 0] = p;
  const u = 1 - t;
  const a = u * u * u;
  const b = 3 * u * u * t;
  const c = 3 * u * t * t;
  const d = t * t * t;
  return { x: a * x0 + b * x1 + c * x2 + d * x3, y: a * y0 + b * y1 + c * y2 + d * y3 };
}

/** 曲线是否穿过某个节点（端点所在的两个节点不算）。取样 32 点，节点往里缩 1px 免得擦边也算。 */
function blocked(p: number[], boxes: Box[]): boolean {
  for (let i = 1; i < 32; i++) {
    const { x, y } = at3(p, i / 32);
    for (const b of boxes) {
      if (x > b.x + 1 && x < b.x + b.w - 1 && y > b.y + 1 && y < b.y + b.h - 1) return true;
    }
  }
  return false;
}

function bezier(p: number[]): Route {
  const [x0 = 0, y0 = 0, x1 = 0, y1 = 0, x2 = 0, y2 = 0, x3 = 0, y3 = 0] = p;
  const spots: Pt[] = [];
  for (let i = 0; i <= 32; i++) spots.push(at3(p, 0.5 + (i % 2 === 0 ? 1 : -1) * Math.ceil(i / 2) * 0.025));
  const ys: number[] = [];
  for (let i = 0; i <= 16; i++) ys.push(at3(p, i / 16).y);
  return {
    d: `M${x0},${y0} C${x1},${y1} ${x2},${y2} ${x3},${y3}`,
    spots,
    reach: Math.max(x0, x1, x2, x3),
    top: Math.min(...ys),
    bottom: Math.max(...ys),
  };
}

/** 折线每 4px 取一个点（去掉两端 10px，免得压在箭头和端点节点上），按离中点的路程排序。 */
function polySpots(pts: Pt[]): Pt[] {
  const out: { p: Pt; s: number }[] = [];
  let run = 0;
  for (let i = 1; i < pts.length; i++) {
    const a = pts[i - 1] as Pt;
    const b = pts[i] as Pt;
    const len = Math.hypot(b.x - a.x, b.y - a.y);
    for (let s = 0; s < len; s += 4) out.push({ p: { x: a.x + ((b.x - a.x) * s) / len, y: a.y + ((b.y - a.y) * s) / len }, s: run + s });
    run += len;
  }
  return out
    .filter((o) => o.s >= 10 && o.s <= run - 10)
    .sort((a, b) => Math.abs(a.s - run / 2) - Math.abs(b.s - run / 2))
    .map((o) => o.p);
}

/**
 * 走通道：起点 (x1, y1) 出发，在起点一侧的列间空隙里竖着拐到通道 y，横穿中间各列，
 * 在终点一侧的空隙里拐回 y2。通道取上下两行之间那条缝的中线，选竖向绕行最少的一条；
 * `prefer` 只在两条一样近时决定走上还是走下；`nudge` 让消息线和同一条缝里的父子边错开。
 */
function channel(x1: number, y1: number, x2: number, y2: number, boxes: Box[], prefer: "above" | "below", nudge: number): Route | null {
  const dir = x2 > x1 ? 1 : -1;
  const lo = Math.min(x1, x2);
  const hi = Math.max(x1, x2);
  const between = boxes.filter((b) => b.x + b.w > lo && b.x < hi);
  if (between.length === 0) return null;
  // 起点、终点旁边的空隙：到最近一个中间节点的边为止，拐点放在空隙中线（最多离端点 20px）。
  const gap1 = dir > 0 ? Math.min(...between.map((b) => b.x)) - x1 : x1 - Math.max(...between.map((b) => b.x + b.w));
  const gap2 = dir > 0 ? x2 - Math.max(...between.map((b) => b.x + b.w)) : Math.min(...between.map((b) => b.x)) - x2;
  if (gap1 <= 0 || gap2 <= 0) return null;
  const lx1 = x1 + dir * Math.min(gap1 / 2, 20);
  const lx2 = x2 - dir * Math.min(gap2 / 2, 20);
  const across = between.filter((b) => b.x + b.w > Math.min(lx1, lx2) && b.x < Math.max(lx1, lx2));
  const free = (c: number) => across.every((b) => c <= b.y - 2 || c >= b.y + b.h + 2);
  const options = across.flatMap((b) => [b.y - 4, b.y + b.h + 4]).filter(free);
  if (options.length === 0) return null;
  const cost = (c: number) => Math.abs(c - y1) + Math.abs(c - y2) + ((c < y2) === (prefer === "above") ? 0 : 0.5);
  const best = options.reduce((a, b) => (cost(b) < cost(a) ? b : a));
  const c = best + (prefer === "above" ? -nudge : nudge);
  const s1 = c >= y1 ? 1 : -1;
  const s2 = y2 >= c ? 1 : -1;
  const r = Math.max(0, Math.min(5, Math.abs(c - y1) / 2, Math.abs(y2 - c) / 2, Math.abs(lx1 - x1), Math.abs(x2 - lx2)));
  const d = [
    `M${x1},${y1}`,
    `H${lx1 - dir * r}`,
    `Q${lx1},${y1} ${lx1},${y1 + s1 * r}`,
    `V${c - s1 * r}`,
    `Q${lx1},${c} ${lx1 + dir * r},${c}`,
    `H${lx2 - dir * r}`,
    `Q${lx2},${c} ${lx2},${c + s2 * r}`,
    `V${y2 - s2 * r}`,
    `Q${lx2},${y2} ${lx2 + dir * r},${y2}`,
    `H${x2}`,
  ].join(" ");
  const spots = polySpots([
    { x: x1, y: y1 },
    { x: lx1, y: y1 },
    { x: lx1, y: c },
    { x: lx2, y: c },
    { x: lx2, y: y2 },
    { x: x2, y: y2 },
  ]);
  return { d, spots, reach: Math.max(x1, x2), top: Math.min(y1, c, y2), bottom: Math.max(y1, c, y2) };
}

/** 父子边：从父节点右侧中点到子节点左侧中点；会穿过中间节点时改走通道。 */
function parentRoute(a: { x: number; y: number }, b: { x: number; y: number }, W: number, boxes: Box[]): Route {
  const x1 = a.x + W;
  const y1 = a.y + NODE_H / 2;
  const x2 = b.x;
  const y2 = b.y + NODE_H / 2;
  const m = (x1 + x2) / 2;
  const p = [x1, y1, m, y1, m, y2, x2, y2];
  if (!blocked(p, boxes)) return bezier(p);
  return channel(x1, y1, x2, y2, boxes, "above", 0) ?? bezier(p);
}

/**
 * 消息连线。和父子边错开：
 * - 不同列：从朝向对方的一侧出发；往右的走节点下部、向下弯，往左的走上部、向上弯，一来一回不重叠；
 *   会穿过中间节点时改走通道（往右的优先走下方的缝，往左的优先走上方的缝）。
 * - 同一列：在节点外侧画弧（右侧放不下就画在左侧），往下、往上的弧半径不同。
 */
function messageRoute(a: { x: number; y: number }, b: { x: number; y: number }, W: number, width: number, boxes: Box[]): Route {
  const H = NODE_H;
  if (Math.abs(a.x - b.x) >= W / 2) {
    const right = b.x > a.x;
    const y = right ? H * 0.72 : H * 0.28;
    const bend = right ? 14 : -14;
    const x1 = right ? a.x + W : a.x;
    const x2 = right ? b.x : b.x + W;
    const y1 = a.y + y;
    const y2 = b.y + y;
    const m = (x1 + x2) / 2;
    const p = [x1, y1, m, y1 + bend, m, y2 + bend, x2, y2];
    if (!blocked(p, boxes)) return bezier(p);
    return channel(x1, y1, x2, y2, boxes, right ? "below" : "above", 2) ?? bezier(p);
  }
  const down = b.y > a.y;
  // 一来一回的两条弧半径差 24，次数胶囊（在弧中点、约 0.75k 处）才不会叠在一起。
  const k = Math.min(30, 14 + Math.abs(b.y - a.y) * 0.08) + (down ? 0 : 24);
  // 同列兄弟之间的右侧没有父子边经过，优先画在右侧；最右一列由画布按需加宽。
  const onRight = a.x + W + k <= width + 56;
  const x = onRight ? a.x + W : a.x;
  const out = onRight ? k : -k;
  const y1 = a.y + H * (down ? 0.66 : 0.34);
  const y2 = b.y + H * (down ? 0.34 : 0.66);
  return bezier([x, y1, x + out, y1, x + out, y2, x, y2]);
}

function messageTitle(m: FlowMessage): string {
  const ago = m.age === "hot" ? "90 秒内" : m.age === "warm" ? "10 分钟内" : "更早";
  return `${m.from} → ${m.to}：${m.count} 条消息，最近一条在${ago}（按${m.seenBy === "sender" ? "发送方" : "接收方"}会话计）`;
}

function MessageEdge({ m, route }: { m: FlowMessage; route: Route }) {
  return (
    <g className={`edge msg ${m.age}`} data-kind="message" data-from={m.from} data-to={m.to} data-age={m.age}>
      <title>{messageTitle(m)}</title>
      <path d={route.d} markerEnd={`url(#flow-arrow-${m.age})`} />
    </g>
  );
}

interface Pill {
  x: number;
  y: number;
  w: number;
  label: string;
}

const PILL_H = 14;

interface Rect {
  x: number;
  y: number;
  w: number;
  h: number;
}

/** 列标题两侧给胶囊留的空：只算字形外框时，胶囊会紧挨在「第 N 步」左边，读起来像标题的一部分。 */
const MARK_GAP = 6;

/** 阶段布局列标题（`.col-mark`，y = 10 是基线，字距 .04em）的包围盒，左右各放宽 MARK_GAP。 */
function markBox(x: number, text: string): Rect {
  const w = widthOf(text, MARK) + [...text].length * MARK.px * 0.04;
  return { x: x - MARK_GAP, y: 10 - MARK.px, w: w + 2 * MARK_GAP, h: MARK.px + 3 };
}

/**
 * 给每条消息的次数胶囊找位置：沿路径从中点往两边试，第一个既不压任何节点、也不压已放好的胶囊的点。
 * 新近的先放（占最好的位置）；hot 先试「N · 最近」，放不下再只写次数；都放不下取重叠最少的点。
 */
function placePills(items: { m: FlowMessage; route: Route }[], boxes: Rect[], soft: Rect[]): Map<FlowMessage, Pill> {
  const order: FlowMessage["age"][] = ["hot", "warm", "cold"];
  const taken: { x: number; y: number; w: number; h: number }[] = [];
  // 胶囊和节点（权重 4）、已放胶囊与列标题留空区（权重 1）重叠的面积；0 就是放得下。
  const cost = (x: number, y: number, w: number) => {
    const l = x - w / 2;
    const t = y - PILL_H / 2;
    const area = (b: { x: number; y: number; w: number; h: number }, pad: number) =>
      Math.max(0, Math.min(l + w, b.x + b.w + pad) - Math.max(l, b.x - pad)) * Math.max(0, Math.min(t + PILL_H, b.y + b.h + pad) - Math.max(t, b.y - pad));
    return boxes.reduce((a, b) => a + 4 * area(b, 1), 0) + soft.reduce((a, b) => a + area(b, 0), 0) + taken.reduce((a, b) => a + area(b, 2), 0);
  };
  const out = new Map<FlowMessage, Pill>();
  for (const { m, route } of [...items].sort((a, b) => order.indexOf(a.m.age) - order.indexOf(b.m.age))) {
    const labels = m.age === "hot" ? [`${m.count} · 最近`, `${m.count}`] : [`${m.count}`];
    let pick: Pill | null = null;
    for (const label of labels) {
      const w = widthOf(label, PILL) + 10;
      const at = route.spots.find((p) => cost(p.x, p.y, w) === 0);
      if (at !== undefined) {
        pick = { x: at.x, y: at.y, w, label };
        break;
      }
    }
    if (pick === null) {
      const label = `${m.count}`;
      const w = widthOf(label, PILL) + 10;
      const at = route.spots.reduce<Pt | null>((a, p) => (a === null || cost(p.x, p.y, w) < cost(a.x, a.y, w) ? p : a), null) ?? { x: 0, y: 0 };
      pick = { x: at.x, y: at.y, w, label };
    }
    taken.push({ x: pick.x - pick.w / 2, y: pick.y - PILL_H / 2, w: pick.w, h: PILL_H });
    out.set(m, pick);
  }
  return out;
}

/** 次数胶囊单独一层、画在节点之上；「最近」放不下时只写次数，仍由最亮的线色和悬停提示表达。 */
function MessagePill({ m, pill }: { m: FlowMessage; pill: Pill }) {
  const { x, y, w, label } = pill;
  return (
    <g className={`msg-pill ${m.age}`} data-from={m.from} data-to={m.to}>
      <title>{messageTitle(m)}</title>
      <rect className="pill" x={x - w / 2} y={y - PILL_H / 2} width={w} height={PILL_H} rx={PILL_H / 2} />
      <text x={x} y={y + 3.5} textAnchor="middle">
        {label}
      </text>
    </g>
  );
}

// ---- 阶段布局的泳道与列标题 ----

interface Lane {
  key: string;
  x: number;
  y: number;
  w: number;
  h: number;
}

/** 每个团队（根下面一棵子树）一条泳道：包住负责人和全部成员。 */
function lanes(flow: FlowGraph, shape: Shape): Lane[] {
  const known = new Set(flow.nodes.map((n) => n.address));
  const kids = new Map<string, string[]>();
  for (const n of flow.nodes) {
    if (n.parent === null || !known.has(n.parent)) continue;
    kids.set(n.parent, [...(kids.get(n.parent) ?? []), n.address]);
  }
  const roots = flow.nodes.filter((n) => n.parent === null || !known.has(n.parent));
  const out: Lane[] = [];
  for (const r of roots) {
    for (const team of kids.get(r.address) ?? []) {
      const seen = new Set<string>();
      const stack = [team];
      let top = Infinity;
      let bottom = -Infinity;
      let left = Infinity;
      while (stack.length > 0) {
        const at = stack.pop() as string;
        if (seen.has(at)) continue;
        seen.add(at);
        const p = shape.pos.get(at);
        if (p !== undefined) {
          top = Math.min(top, p.y);
          bottom = Math.max(bottom, p.y + NODE_H);
          left = Math.min(left, p.x);
        }
        stack.push(...(kids.get(at) ?? []));
      }
      if (top === Infinity) continue;
      out.push({ key: team, x: left - 8, y: top - 4, w: shape.width - left + 8, h: bottom - top + 8 });
    }
  }
  return out;
}

/** 列标题：没有消息连线时列号只表示层级（成员、再下一层……），有连线时才是工作的先后步骤。 */
function markText(text: string, hasSteps: boolean): string {
  if (text === "lead") return "根";
  if (text === "team") return "负责人";
  const n = text.replace("step ", "");
  if (hasSteps) return `第 ${n} 步`;
  return n === "1" ? "成员" : `下 ${Number(n) - 1} 层`;
}

// ---- 图例 ----

function Legend({ flow }: { flow: FlowGraph }) {
  const statuses: Status[] = ["working", "blocked", "done", "idle"];
  const cls: Record<Status, string> = { working: "w", blocked: "b", done: "d", idle: "i" };
  // activity 出错时旧连线还留在图上，图例也要留着解释它们。
  const activity = flow.activity === "ok" || flow.messages.length > 0;
  return (
    <ul className="flow-legend" aria-label="图例">
      {statuses.map((s) => (
        <li key={s}>
          <span className={`st ${cls[s]}`}>{STATUS_GLYPH[s]}</span>
          {STATUS_TEXT[s]}
        </li>
      ))}
      <li>
        <svg className="swatch" width={22} height={10} viewBox="0 0 22 10" aria-hidden="true">
          <path className="edge lit" d="M1,5 H21" />
        </svg>
        工作路径
      </li>
      <li>
        <svg className="swatch" width={22} height={12} viewBox="0 0 22 12" aria-hidden="true">
          <rect className="gone-box" x={1} y={1} width={20} height={10} rx={2} />
        </svg>
        终端已不在
      </li>
      {activity ? (
        <>
          <li>
            <svg className="swatch" width={22} height={10} viewBox="0 0 22 10" aria-hidden="true">
              <path className="edge-msg-sample" d="M1,5 H21" />
            </svg>
            消息（数字 = 次数）
          </li>
          <li>
            <span className="chip-sample soft">≈</span>会话是推测的
          </li>
          <li>
            <span className="chip-sample warn">⚠</span>格式已变化
          </li>
        </>
      ) : null}
    </ul>
  );
}

// ---- 画布 ----

export function FlowCanvas({ flow, shape, onOpenStaff }: FlowCanvasProps) {
  const W = shape.W;
  const at = (address: string) => shape.pos.get(address);
  const width = Math.max(shape.width, W);
  const height = Math.max(shape.height, NODE_H);
  const boxes: Box[] = [];
  for (const n of flow.nodes) {
    const p = at(n.address);
    if (p !== undefined) boxes.push({ address: n.address, x: p.x, y: p.y, w: W, h: NODE_H });
  }
  const others = (from: string, to: string) => boxes.filter((b) => b.address !== from && b.address !== to);
  const open = (node: FlowNode) => {
    if (node.kind === "staff" && node.staff !== null) onOpenStaff(node.staff);
  };
  const staged = shape.marks.length > 0;
  const hasSteps = flow.messages.length > 0;
  // 亮的边后画，压在暗的边上面。
  const links = [...flow.links]
    .sort((a, b) => Number(a.lit) - Number(b.lit))
    .flatMap((link) => {
      const a = at(link.from);
      const b = at(link.to);
      return a === undefined || b === undefined ? [] : [{ link, route: parentRoute(a, b, W, others(link.from, link.to)) }];
    });
  const ages: FlowMessage["age"][] = ["cold", "warm", "hot"];
  const messages = [...flow.messages]
    .sort((a, b) => ages.indexOf(a.age) - ages.indexOf(b.age))
    .flatMap((m) => {
      const a = at(m.from);
      const b = at(m.to);
      return a === undefined || b === undefined ? [] : [{ m, route: messageRoute(a, b, W, width, others(m.from, m.to)) }];
    });
  const marks = staged ? shape.marks.map((m) => ({ ...m, label: markText(m.text, hasSteps) })) : [];
  const pills = placePills(
    messages,
    boxes,
    marks.map((m) => markBox(m.x + 2, m.label)),
  );
  // 首行上方（或末行下方）的通道和胶囊会超出 0..height：viewBox 按它们的极值往外扩，不裁掉。
  const pillYs = [...pills.values()].map((p) => p.y);
  const top = Math.floor(
    Math.min(-4, ...messages.map(({ route }) => route.top - 2), ...links.map(({ route }) => route.top - 2), ...pillYs.map((y) => y - PILL_H / 2 - 2)),
  );
  const bottom = Math.ceil(
    Math.max(height + 8, ...messages.map(({ route }) => route.bottom + 2), ...links.map(({ route }) => route.bottom + 2), ...pillYs.map((y) => y + PILL_H / 2 + 2)),
  );
  // 只在最右一列真有同列消息弧时才加宽，免得平白多出横向滚动条。
  const pad = Math.max(0, ...messages.map(({ route }) => Math.ceil(route.reach - width + 2)));

  return (
    <>
      <Legend flow={flow} />
      <svg
        className={staged ? "flow-canvas stages" : "flow-canvas tree"}
        width={width + pad}
        height={bottom - top}
        viewBox={`0 ${top} ${width + pad} ${bottom - top}`}
        role="group"
        aria-label={`协作图：${flow.nodes.length} 个节点`}
      >
        <defs>
          {ages.map((age) => (
            <marker
              key={age}
              id={`flow-arrow-${age}`}
              className={`arrow ${age}`}
              viewBox="0 0 8 8"
              refX={7}
              refY={4}
              markerWidth={7}
              markerHeight={7}
              markerUnits="userSpaceOnUse"
              orient="auto"
            >
              <path d="M0,0 L8,4 L0,8 z" />
            </marker>
          ))}
        </defs>
        {staged ? (
          <g className="lanes">
            {lanes(flow, shape).map((l, i) => (
              <rect key={l.key} className={i % 2 === 0 ? "lane" : "lane alt"} x={l.x} y={l.y} width={l.w} height={l.h} rx={5} />
            ))}
            {marks.map((m) => (
              <text key={`${m.text}@${m.x}`} className="col-mark" x={m.x + 2} y={10}>
                {m.label}
              </text>
            ))}
          </g>
        ) : null}
        <g className="links">
          {links.map(({ link, route }) => (
            <path
              key={`p:${link.from}>${link.to}`}
              className={link.lit ? "edge lit" : "edge"}
              data-kind="parent"
              data-from={link.from}
              data-to={link.to}
              d={route.d}
            />
          ))}
        </g>
        <g className="msgs">
          {messages.map(({ m, route }) => (
            <MessageEdge key={`m:${m.from}>${m.to}`} m={m} route={route} />
          ))}
        </g>
        <g className="nodes">
          {flow.nodes.map((node) => {
            const p = at(node.address);
            if (p === undefined) return null;
            return <NodeBox key={node.address} node={node} x={p.x} y={p.y} W={W} onOpen={open} />;
          })}
        </g>
        <g className="msg-pills">
          {messages.map(({ m }) => {
            const pill = pills.get(m);
            return pill === undefined ? null : <MessagePill key={`n:${m.from}>${m.to}`} m={m} pill={pill} />;
          })}
        </g>
      </svg>
    </>
  );
}
