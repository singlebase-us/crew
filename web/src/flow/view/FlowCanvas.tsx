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

// ---- 文字宽度估算（与 app.css 的字号一致）----

const NAME_PX = 13;
const SUB_PX = 11.5;
const MONO_PX = 11;
const CHIP_PX = 10.5;

function isWide(ch: string): boolean {
  const c = ch.codePointAt(0) ?? 0;
  return c >= 0x2e80 || (c >= 0x2600 && c <= 0x27bf);
}

/** 估算宽度：全角按 1em，等宽按 0.6em，比例字体按 0.56em（偏宽，宁可早截断也不溢出）。 */
function widthOf(text: string, px: number, mono = false): number {
  let w = 0;
  for (const ch of text) w += isWide(ch) ? px : px * (mono ? 0.6 : 0.56);
  return w;
}

/** 截到 `max` 像素以内，截断时末尾加「…」。 */
function fit(text: string, max: number, px: number, mono = false): string {
  if (widthOf(text, px, mono) <= max) return text;
  let out = "";
  let w = px * 0.6;
  for (const ch of text) {
    const cw = isWide(ch) ? px : px * (mono ? 0.6 : 0.56);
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
    if (s.parse.status === "not_located") out.push({ key: "nl", text: "未定位", tone: "soft", title: s.parse.hint });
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
  const addrW = showAddr ? widthOf(addrText, MONO_PX, true) + 10 : 0;
  const line1Room = W - 26 - 8 - addrW;
  const name = fit(primary(node), line1Room, NAME_PX);
  const nameW = widthOf(name, NAME_PX) + 6;
  const rest = line1Room - nameW;
  const tail = suffix(node);
  const tailText = tail === "" || rest < 40 ? "" : fit(tail, rest, SUB_PX);

  // 第二行：头衔 · 模型（根：位置）……… 标记
  const marks = chips(node);
  const chipW = marks.map((c) => widthOf(c.text, CHIP_PX) + 10);
  const chipsW = chipW.reduce((a, b) => a + b + 4, 0);
  let subRoom = W - 12 - 8 - chipsW;
  const title = gone ? "终端已不在" : node.kind === "root" ? (node.where ?? "") : (node.title ?? "");
  const model = gone || node.kind === "root" ? "" : (node.model ?? "");
  const titleText = fit(title, subRoom, SUB_PX);
  subRoom -= widthOf(titleText, SUB_PX);
  const sepW = titleText !== "" ? widthOf(" · ", SUB_PX) : 0;
  const modelText = model === "" || subRoom - sepW < 30 ? "" : fit(model, subRoom - sepW, MONO_PX, true);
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


/** 三次贝塞尔在 t = 0.5 处的点：(P0 + 3P1 + 3P2 + P3) / 8。 */
function mid(p: number[]): { x: number; y: number } {
  const [x0 = 0, y0 = 0, x1 = 0, y1 = 0, x2 = 0, y2 = 0, x3 = 0, y3 = 0] = p;
  return { x: (x0 + 3 * x1 + 3 * x2 + x3) / 8, y: (y0 + 3 * y1 + 3 * y2 + y3) / 8 };
}

/**
 * 消息连线的路径。和父子边错开：
 * - 不同列：从朝向对方的一侧出发；往右的走节点下部、向下弯，往左的走上部、向上弯，一来一回不重叠；
 * - 同一列：在节点外侧画弧（右侧放不下就画在左侧），往下、往上的弧半径不同。
 */
function messagePath(a: { x: number; y: number }, b: { x: number; y: number }, W: number, width: number): number[] {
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
    return [x1, y1, m, y1 + bend, m, y2 + bend, x2, y2];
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
  return [x, y1, x + out, y1, x + out, y2, x, y2];
}

function MessageEdge({ m, d }: { m: FlowMessage; d: number[] }) {
  const [x0, y0, x1, y1, x2, y2, x3, y3] = d;
  const c = mid(d);
  // 两列之间的空隙放不下「N · 最近」时只写次数；「最近」仍由最亮的线色和悬停提示表达。
  const gap = Math.abs((x3 ?? 0) - (x0 ?? 0));
  const full = `${m.count} · 最近`;
  const label = m.age === "hot" && (gap === 0 || gap >= widthOf(full, CHIP_PX) + 22) ? full : `${m.count}`;
  const w = widthOf(label, CHIP_PX) + 10;
  const ago = m.age === "hot" ? "90 秒内" : m.age === "warm" ? "10 分钟内" : "更早";
  return (
    <g className={`edge msg ${m.age}`} data-kind="message" data-from={m.from} data-to={m.to} data-age={m.age}>
      <title>{`${m.from} → ${m.to}：${m.count} 条消息，最近一条在${ago}（按${m.seenBy === "sender" ? "发送方" : "接收方"}会话计）`}</title>
      <path d={`M${x0},${y0} C${x1},${y1} ${x2},${y2} ${x3},${y3}`} markerEnd={`url(#flow-arrow-${m.age})`} />
      <rect className="pill" x={c.x - w / 2} y={c.y - 7} width={w} height={14} rx={7} />
      <text x={c.x} y={c.y + 3.5} textAnchor="middle">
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
  const activity = flow.activity === "ok";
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
  // 只在最右一列真有同列消息弧时才加宽，免得平白多出横向滚动条。
  let pad = 0;
  for (const m of flow.messages) {
    const a = at(m.from);
    const b = at(m.to);
    if (a === undefined || b === undefined || Math.abs(a.x - b.x) >= W / 2) continue;
    pad = Math.max(pad, Math.ceil((messagePath(a, b, W, width)[2] ?? 0) - width + 2));
  }
  const open = (node: FlowNode) => {
    if (node.kind === "staff" && node.staff !== null) onOpenStaff(node.staff);
  };
  const staged = shape.marks.length > 0;
  const hasSteps = flow.messages.length > 0;
  // 亮的边后画，压在暗的边上面。
  const links = [...flow.links].sort((a, b) => Number(a.lit) - Number(b.lit));
  const ages: FlowMessage["age"][] = ["cold", "warm", "hot"];
  const messages = [...flow.messages].sort((a, b) => ages.indexOf(a.age) - ages.indexOf(b.age));

  return (
    <>
      <Legend flow={flow} />
      <svg
        className={staged ? "flow-canvas stages" : "flow-canvas tree"}
        width={width + pad}
        height={height + 12}
        viewBox={`0 -4 ${width + pad} ${height + 12}`}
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
            {shape.marks.map((m) => (
              <text key={`${m.text}@${m.x}`} className="col-mark" x={m.x + 2} y={10}>
                {markText(m.text, hasSteps)}
              </text>
            ))}
          </g>
        ) : null}
        <g className="links">
          {links.map((link) => {
            const a = at(link.from);
            const b = at(link.to);
            if (a === undefined || b === undefined) return null;
            const x1 = a.x + W;
            const y1 = a.y + NODE_H / 2;
            const x2 = b.x;
            const y2 = b.y + NODE_H / 2;
            const m = (x1 + x2) / 2;
            return (
              <path
                key={`p:${link.from}>${link.to}`}
                className={link.lit ? "edge lit" : "edge"}
                data-kind="parent"
                data-from={link.from}
                data-to={link.to}
                d={`M${x1},${y1} C${m},${y1} ${m},${y2} ${x2},${y2}`}
              />
            );
          })}
        </g>
        <g className="msgs">
          {messages.map((m) => {
            const a = at(m.from);
            const b = at(m.to);
            if (a === undefined || b === undefined) return null;
            return <MessageEdge key={`m:${m.from}>${m.to}`} m={m} d={messagePath(a, b, W, width)} />;
          })}
        </g>
        <g className="nodes">
          {flow.nodes.map((node) => {
            const p = at(node.address);
            if (p === undefined) return null;
            return <NodeBox key={node.address} node={node} x={p.x} y={p.y} W={W} onOpen={open} />;
          })}
        </g>
      </svg>
    </>
  );
}
