// 协作图的 SVG：节点、父子边、消息连线。最简结构（无装饰），视觉由 ui-designer 在这里替换。
//
// 只接收 props（FlowGraph 和布局结果），不发请求、不引数据 hook（PLAN §4.16）。
// 坐标一律用 SVG 属性，不用 style={{}}（CSP）。稳定句柄：
// `.node[data-address]`（员工另带 `data-staff`）、`.node.lit`、`.edge[data-from][data-to]`。

import type { KeyboardEvent } from "react";
import type { FlowGraph, FlowNode, Shape, Status } from "../model.ts";

/** 节点尺寸：布局按它摆位置。 */
export const NODE_W = 200;
export const NODE_H = 44;

/** 状态一定和字形一起出现，不只靠颜色（同左栏实例树）。 */
export const STATUS_GLYPH: Record<Status, string> = { working: "●", idle: "◐", blocked: "▲", done: "✓" };

export interface FlowCanvasProps {
  flow: FlowGraph;
  shape: Shape;
  onOpenStaff: (staff: string) => void;
}

function label(node: FlowNode): string {
  if (node.kind === "root") return node.name ?? node.address;
  return node.staff ?? node.name ?? node.address;
}

/** 会话标记（FL2）：`≈` 猜的会话、`⚠` 格式已变化、未定位。activity 不可用时都不出现。 */
function marks(node: FlowNode): string {
  const s = node.session;
  if (s === null) return "";
  const out: string[] = [];
  if (s.location.match === "guess") out.push("≈");
  if (s.parse.status === "format_changed") out.push("⚠ 格式已变化");
  if (s.parse.status === "not_located") out.push("未定位");
  return out.length === 0 ? "" : ` ${out.join(" ")}`;
}

function hover(node: FlowNode): string {
  const parts = [node.where ?? "", node.address];
  if (node.rawStatus !== null) parts.push(`status: ${node.rawStatus}`);
  const parse = node.session?.parse;
  if (parse?.status === "format_changed") parts.push(`${parse.format} 缺字段：${parse.missing.join("、")}`);
  if (parse?.status === "not_located") parts.push(parse.hint);
  if (node.present === false) parts.push("终端已不在");
  if (node.cycle) parts.push("父子关系成环，已断开");
  return parts.filter((p) => p !== "").join(" · ");
}

export function FlowCanvas({ flow, shape, onOpenStaff }: FlowCanvasProps) {
  const W = shape.W;
  const H = NODE_H;
  const at = (address: string) => shape.pos.get(address);
  const open = (node: FlowNode) => {
    if (node.kind === "staff" && node.staff !== null) onOpenStaff(node.staff);
  };
  const onKey = (node: FlowNode) => (event: KeyboardEvent) => {
    if (event.key === "Enter" || event.key === " ") {
      event.preventDefault();
      open(node);
    }
  };
  return (
    <svg
      width={Math.max(shape.width, W) + 2}
      height={Math.max(shape.height, H) + 2}
      viewBox={`-1 -1 ${Math.max(shape.width, W) + 2} ${Math.max(shape.height, H) + 2}`}
      role="img"
      aria-label="协作图"
    >
      {flow.links.map((link) => {
        const a = at(link.from);
        const b = at(link.to);
        if (a === undefined || b === undefined) return null;
        const x1 = a.x + W;
        const y1 = a.y + H / 2;
        const x2 = b.x;
        const y2 = b.y + H / 2;
        const mid = (x1 + x2) / 2;
        return (
          <path
            key={`p:${link.from}>${link.to}`}
            className={link.lit ? "edge lit" : "edge"}
            data-kind="parent"
            data-from={link.from}
            data-to={link.to}
            d={`M${x1},${y1} C${mid},${y1} ${mid},${y2} ${x2},${y2}`}
            fill="none"
            stroke="currentColor"
          />
        );
      })}
      {flow.messages.map((m) => {
        const a = at(m.from);
        const b = at(m.to);
        if (a === undefined || b === undefined) return null;
        const x1 = a.x + W / 2;
        const y1 = a.y + H;
        const x2 = b.x + W / 2;
        const y2 = b.y + H;
        return (
          <g key={`m:${m.from}>${m.to}`} className="edge msg" data-kind="message" data-from={m.from} data-to={m.to} data-age={m.age}>
            <path d={`M${x1},${y1} Q${(x1 + x2) / 2},${Math.max(y1, y2) + 24} ${x2},${y2}`} fill="none" stroke="currentColor" strokeDasharray="4 3" />
            <text x={(x1 + x2) / 2} y={Math.max(y1, y2) + 20} textAnchor="middle" fill="currentColor" fontSize="11">
              {m.count}
            </text>
          </g>
        );
      })}
      {flow.nodes.map((node) => {
        const p = at(node.address);
        if (p === undefined) return null;
        const clickable = node.kind === "staff" && node.staff !== null;
        const sub = [node.title, node.model].filter((x) => x !== null && x !== "").join(" · ");
        return (
          <g
            key={node.address}
            className={node.lit ? "node lit" : "node"}
            data-address={node.address}
            data-staff={node.staff ?? undefined}
            data-kind={node.kind}
            data-status={node.status}
            transform={`translate(${p.x},${p.y})`}
            tabIndex={clickable ? 0 : undefined}
            role={clickable ? "link" : undefined}
            aria-label={clickable ? `打开员工 ${node.staff}` : undefined}
            onClick={clickable ? () => open(node) : undefined}
            onKeyDown={clickable ? onKey(node) : undefined}
          >
            <title>{hover(node)}</title>
            <rect width={W} height={H} rx={4} fill="none" stroke="currentColor" />
            <text x={8} y={18} fill="currentColor" fontSize="13">
              {`${STATUS_GLYPH[node.status]} ${label(node)}${marks(node)}`}
            </text>
            <text x={8} y={35} fill="currentColor" fontSize="11" opacity={0.7}>
              {sub || node.address}
            </text>
          </g>
        );
      })}
    </svg>
  );
}
