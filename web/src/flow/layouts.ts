// 协作图的「环形」布局（#296 demo）：纯计算，不 import React、不碰 DOM、不读时钟、不用随机数，
// 同样的输入同样的输出；`make web-test` 用 `node --test` 直接加载。
//
// 做法参考用户装在 herdr-app 里的 Agent Flow mod（MarcozVD/herdr-agent-flow，MIT）的 radial：领头的在中间，
// 每一层一圈，每个人分到的角度按他下面的人数分，再把重叠的推开。这里按 crew 的节点（宽而矮的卡片）和汇报树
// 用 TS 重写，没有拷原文。（「有机」试过，用户 2026-12-09 删掉了。）
//
// 坐标是节点左上角；返回前平移到 (0, 0)。

import type { FlowNode, Point } from "./model.ts";

type N = Pick<FlowNode, "address" | "parent">;

interface Size {
  W: number;
  H: number;
}

/** 卡片之间至少留的空：横向、纵向。 */
const GAP_X = 28;
const GAP_Y = 22;

/** 有父的节点挂在父下面；没有父（或父不在图上）的是根。第一个根放中间，其余的根当它的孩子挂在第一圈。 */
function forest(nodes: readonly N[]): { center: string | null; kids: Map<string, string[]> } {
  const known = new Set(nodes.map((n) => n.address));
  const kids = new Map<string, string[]>(nodes.map((n) => [n.address, []]));
  const roots: string[] = [];
  for (const n of nodes) {
    if (n.parent !== null && known.has(n.parent) && n.parent !== n.address) kids.get(n.parent)?.push(n.address);
    else roots.push(n.address);
  }
  const center = roots[0] ?? nodes[0]?.address ?? null;
  if (center !== null) for (const r of roots.slice(1)) kids.get(center)?.push(r);
  return { center, kids };
}

/** 把两两重叠的卡片沿重叠少的那个方向各推开一半，最多 `rounds` 轮。 */
function separate(pos: Map<string, Point>, { W, H }: Size, rounds: number): void {
  const list = [...pos.values()];
  for (let r = 0; r < rounds; r++) {
    let moved = false;
    for (let i = 0; i < list.length; i++) {
      for (let j = i + 1; j < list.length; j++) {
        const a = list[i] as Point;
        const b = list[j] as Point;
        const ox = W + GAP_X - Math.abs(a.x - b.x);
        const oy = H + GAP_Y - Math.abs(a.y - b.y);
        if (ox <= 0 || oy <= 0) continue;
        moved = true;
        // 完全重合时按先后定方向，结果仍然确定。
        if (oy / (H + GAP_Y) < ox / (W + GAP_X)) {
          const s = ((a.y < b.y || (a.y === b.y && i < j) ? -1 : 1) * oy) / 2;
          a.y += s;
          b.y -= s;
        } else {
          const s = ((a.x < b.x || (a.x === b.x && i < j) ? -1 : 1) * ox) / 2;
          a.x += s;
          b.x -= s;
        }
      }
    }
    if (!moved) break;
  }
}

/** 平移到 (0, 0)、取整，并算出整张图的宽高。 */
function settle(pos: Map<string, Point>, { W, H }: Size): { pos: Map<string, Point>; width: number; height: number } {
  const xs = [...pos.values()].map((p) => p.x);
  const ys = [...pos.values()].map((p) => p.y);
  const dx = xs.length > 0 ? -Math.min(...xs) : 0;
  const dy = ys.length > 0 ? -Math.min(...ys) : 0;
  const out = new Map([...pos].map(([k, p]) => [k, { x: Math.round(p.x + dx), y: Math.round(p.y + dy) }]));
  const width = Math.max(0, ...[...out.values()].map((p) => p.x + W));
  const height = Math.max(0, ...[...out.values()].map((p) => p.y + H));
  return { pos: out, width, height };
}

/** 各节点中心的环形坐标（中心在 (0, 0)）。 */
function rings(nodes: readonly N[], size: Size): Map<string, Point> {
  const { W, H } = size;
  const { center, kids } = forest(nodes);
  const out = new Map<string, Point>();
  if (center === null) return out;
  // 每人下面的叶子数（自己是叶子算 1），与深度。
  const leaves = new Map<string, number>();
  const depth = new Map<string, number>();
  const walk = (a: string, d: number): number => {
    if (depth.has(a)) return 0; // 环已在后端断开，这里再防一手
    depth.set(a, d);
    const n = (kids.get(a) ?? []).reduce((s, k) => s + walk(k, d + 1), 0) || 1;
    leaves.set(a, n);
    return n;
  };
  walk(center, 0);
  // 每一圈的人数决定圈有多大：宽卡片横着排得开，所以用椭圆（横半径大）。
  const perRing = new Map<number, number>();
  for (const d of depth.values()) perRing.set(d, (perRing.get(d) ?? 0) + 1);
  let rx = W + GAP_X * 2;
  let ry = H * 2 + GAP_Y * 2;
  for (const [d, count] of perRing) {
    if (d === 0) continue;
    // 椭圆周长的近似；每人至少要占一个「卡片对角线」那么长的弧。
    const need = count * (Math.hypot(W, H) * 0.62 + GAP_X);
    const have = 2 * Math.PI * Math.sqrt((rx * rx + ry * ry) / 2) * d;
    if (have < need) {
      const k = need / have;
      rx *= k;
      ry *= k;
    }
  }
  const put = (a: string, a0: number, a1: number) => {
    const d = depth.get(a) ?? 0;
    const mid = (a0 + a1) / 2;
    out.set(a, { x: rx * d * Math.cos(mid), y: ry * d * Math.sin(mid) });
    const list = (kids.get(a) ?? []).filter((k) => depth.get(k) === d + 1);
    const total = list.reduce((s, k) => s + (leaves.get(k) ?? 1), 0) || 1;
    let at = a0;
    for (const k of list) {
      const span = ((a1 - a0) * (leaves.get(k) ?? 1)) / total;
      put(k, at, at + span);
      at += span;
    }
  };
  // 从正上方开始顺时针排；不在树上的（成环的残余）放到最外圈之外。
  put(center, -Math.PI / 2, Math.PI * 1.5);
  let i = 0;
  for (const n of nodes) {
    if (out.has(n.address)) continue;
    const maxD = Math.max(1, ...depth.values()) + 1;
    out.set(n.address, { x: rx * maxD * Math.cos(i), y: ry * maxD * Math.sin(i) });
    i += 0.7;
  }
  return out;
}

const toCorner = (centers: Map<string, Point>, { W, H }: Size) =>
  new Map([...centers].map(([k, p]) => [k, { x: p.x - W / 2, y: p.y - H / 2 }]));

/** 环形：领头的在中间，每一层一圈，角度按下面的人数分。 */
export function radialLayout(nodes: readonly N[], size: Size): { pos: Map<string, Point>; width: number; height: number } {
  const pos = toCorner(rings(nodes, size), size);
  separate(pos, size, 80);
  return settle(pos, size);
}
