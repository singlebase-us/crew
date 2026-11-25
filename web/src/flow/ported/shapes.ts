// 移植自 herdr-agent-flow@1201a7c 的 mods/agent-flow/shapes.js（MIT，见同目录 LICENSE、ORIGIN）。
// 只取 tree、stages 及其辅助函数（PLAN §4.16）；radial、organic、choose 不移植。
// 与上游行为不同的地方：tree 的列距有下限 `W + COL_GAP`；stages 的节点宽不低于 `STAGE_MIN_W`、
// 列间空隙不低于 `COL_GAP`（有消息连线时 `PILL_GAP`）。上游深、窄或多列时节点会重叠、被压窄。
// stages 还压掉没有节点的列（上游按列号直接排，会留下整列空白）；列标题仍写真实步数。
//
// 纯几何：节点是 { key, parent }，routes 是不属于父子的 { from, to } 消息，每种布局返回
// key -> { x, y }（节点左上角）和画布尺寸。同样的输入得到同样的输出，不用随机数。
// 不 import React、不碰 DOM：`make web-test` 用 node --test 直接加载这个文件。

export interface ShapeNode {
  key: string;
  parent: string | null;
}

export interface Route {
  from: string;
  to: string;
}

export interface ShapeOptions {
  /** 摆在第一位的根（没有就按输入顺序）。 */
  lead?: string | null;
  /** 可用宽度；列距在 `W + 70` 以内按它摊开。 */
  room: number;
  /** 节点宽、高。 */
  W: number;
  H: number;
}

export interface Point {
  x: number;
  y: number;
}

/** 阶段布局的列标题：`lead`、`team`、`step N`。 */
export interface Mark {
  x: number;
  text: string;
}

export interface Shape {
  pos: Map<string, Point>;
  width: number;
  height: number;
  /** 节点宽（阶段布局在列多时会收窄）。 */
  W: number;
  marks: Mark[];
}

const kidsOf = (nodes: ShapeNode[], key: string): ShapeNode[] => nodes.filter((n) => n.parent === key);

function forest(nodes: ShapeNode[], lead: string | null | undefined): ShapeNode[] {
  const known = new Set(nodes.map((n) => n.key));
  const lift = (n: ShapeNode): number => (n.key === lead ? 1 : 0);
  return nodes.filter((n) => n.parent === null || !known.has(n.parent)).sort((a, b) => lift(b) - lift(a));
}

function widthOf(pos: Map<string, Point>, W: number): number {
  let right = 0;
  for (const p of pos.values()) right = Math.max(right, p.x + W);
  return right;
}

/** 生长的树：一层一列，一个叶子一行，父节点纵向居于子节点中间。 */
/** tree 布局相邻两列节点之间的最小空隙（px）。 */
export const COL_GAP = 28;

/** 阶段布局收窄节点的下限（px）：低于它视图连名字都放不下（地址在 150 以下隐藏）。 */
export const STAGE_MIN_W = 160;

/** 有消息连线时阶段布局相邻两列的最小空隙（px）：要放得下一个次数胶囊。 */
export const PILL_GAP = 40;

export function tree(nodes: ShapeNode[], _routes: Route[], { lead, room, W, H }: ShapeOptions): Shape {
  const pos = new Map<string, Point>();
  const ROW = H + 8;
  let leaf = 0;
  let depth = 0;
  const seen = new Set<string>();
  const depths = new Map<string, number>();
  const place = (n: ShapeNode, d: number): number | null => {
    if (seen.has(n.key)) return null;
    seen.add(n.key);
    depth = Math.max(depth, d);
    const ys = kidsOf(nodes, n.key)
      .map((k) => place(k, d + 1))
      .filter((y): y is number => y !== null);
    const first = ys[0];
    const last = ys[ys.length - 1];
    const y = first !== undefined && last !== undefined ? (first + last) / 2 : leaf++;
    depths.set(n.key, d);
    pos.set(n.key, { x: 0, y: Math.round(y * ROW) });
    return y;
  };
  for (const r of forest(nodes, lead)) {
    place(r, 0);
    leaf += 0.3;
  }
  const col = depth ? (room - W) / depth : 0;
  // 相对上游的改动：列距不低于 W + COL_GAP。上游只有上限，深、窄时相邻列的节点会叠在一起；
  // 宁可画布超出 room（由视图横向滚动），也不让节点重叠。
  const step = Math.max(Math.min(col, W + 70), W + COL_GAP);
  for (const [key, p] of pos) p.x = Math.round((depths.get(key) ?? 0) * step);
  return { pos, width: widthOf(pos, W), height: Math.ceil(leaf) * ROW, W, marks: [] };
}

/** 发给或来自根的消息不算工作的一步。 */
function steps(nodes: ShapeNode[], routes: Route[]): Route[] {
  const known = new Set(nodes.map((n) => n.key));
  const top = new Set(nodes.filter((n) => n.parent === null || !known.has(n.parent)).map((n) => n.key));
  return routes.filter((r) => !top.has(r.from) && !top.has(r.to));
}

/** 按消息排先后：工作经过了几手。回到前面某人的消息是环，不推进任何人。 */
export function ranks(nodes: ShapeNode[], routes: Route[]): { stage: Map<string, number>; loops: number; top: number } {
  const next = new Map<string, string[]>();
  for (const r of routes) next.set(r.from, [...(next.get(r.from) ?? []), r.to]);
  const state = new Map<string, 1 | 2>();
  const rank = new Map<string, number>();
  let loops = 0;
  const visit = (key: string): void => {
    state.set(key, 1);
    let best = 0;
    for (const to of next.get(key) ?? []) {
      if (state.get(to) === 1) {
        loops++;
        continue;
      }
      if (!state.has(to)) visit(to);
      best = Math.max(best, (rank.get(to) ?? 0) + 1);
    }
    state.set(key, 2);
    rank.set(key, best);
  };
  for (const n of nodes) if (next.has(n.key) && !state.has(n.key)) visit(n.key);
  const top = Math.max(0, ...rank.values());
  const stage = new Map<string, number>();
  for (const n of nodes) {
    const r = rank.get(n.key);
    if (r !== undefined) stage.set(n.key, top - r);
  }
  for (const r of routes) if (!stage.has(r.to)) stage.set(r.to, top);
  return { stage, loops, top };
}

/** 从上往下数第几层：根为 0。 */
function tiers(nodes: ShapeNode[]): Map<string, number> {
  const byKey = new Map(nodes.map((n) => [n.key, n]));
  const tier = new Map<string, number>();
  const of = (n: ShapeNode, seen: Set<string>): number => {
    const known = tier.get(n.key);
    if (known !== undefined) return known;
    const parent = n.parent === null ? undefined : byKey.get(n.parent);
    const d = parent !== undefined && !seen.has(n.key) ? of(parent, seen.add(n.key)) + 1 : 0;
    tier.set(n.key, d);
    return d;
  };
  for (const n of nodes) of(n, new Set());
  return tier;
}

/**
 * 每个团队一条泳道：根，然后团队负责人，然后成员按工作先后分列。
 * 列号 = max(2 + 步骤号, 父的列 + 1)：不管步骤怎么说，子节点总在父节点右边。
 * 相对上游的改动：列号会跳（例如负责人发出的第一条消息让成员从第 1 步起算，第 0 步那列就空着），
 * 上游照列号摆，留下整列空白。这里只摆有节点的列，后面的列左移、先后不变；标题仍按真实列号
 * 写（`step 2`），被跳过的步不出现，不重新编号。
 */
export function stages(nodes: ShapeNode[], routes: Route[], { lead, room, W, H }: ShapeOptions): Shape {
  const { stage } = ranks(nodes, steps(nodes, routes));
  const tier = tiers(nodes);
  const pos = new Map<string, Point>();
  const ROW = H + 8;
  const col = new Map<string, number>();
  const seen = new Set<string>();
  const place = (n: ShapeNode): void => {
    if (seen.has(n.key)) return;
    seen.add(n.key);
    for (const k of kidsOf(nodes, n.key)) {
      const t = tier.get(k.key) ?? 0;
      col.set(k.key, t < 2 ? t : Math.max(2 + (stage.get(k.key) ?? 0), (col.get(n.key) ?? 0) + 1));
      place(k);
    }
  };
  const roots = forest(nodes, lead);
  for (const r of roots) {
    col.set(r.key, 0);
    place(r);
  }
  const used = [...new Set(col.values())].sort((a, b) => a - b);
  const slot = new Map(used.map((c, i) => [c, i]));
  const cols = used.length;
  // 先按上游把节点收窄以塞进 room，但不低于 STAGE_MIN_W；列距同样有下限，
  // 塞不下时画布超出 room，由视图横向滚动。
  const fit = Math.min(W, Math.max(STAGE_MIN_W, Math.floor((room - (cols - 1) * 14) / cols)));
  const gap = routes.length > 0 ? PILL_GAP : COL_GAP;
  const step = cols > 1 ? Math.max(Math.min((room - fit) / (cols - 1), fit + 60), fit + gap) : 0;
  const start = 20;
  let row = 0;
  const members = (n: ShapeNode, seenM: Set<string>): ShapeNode[] =>
    kidsOf(nodes, n.key).flatMap((k) => (seenM.has(k.key) ? [] : (seenM.add(k.key), [k, ...members(k, seenM)])));
  for (const r of roots) {
    const first = row;
    for (const team of kidsOf(nodes, r.key)) {
      const lane = row;
      const used = new Map<number, number>();
      for (const m of members(team, new Set([team.key]))) {
        const c = col.get(m.key) ?? 0;
        const n = (used.get(c) ?? 0) + 1;
        used.set(c, n);
        pos.set(m.key, { x: Math.round((slot.get(c) ?? 0) * step), y: start + (lane + n - 1) * ROW });
      }
      const size = Math.max(1, ...used.values());
      pos.set(team.key, { x: Math.round(step), y: start + Math.round((lane + (size - 1) / 2) * ROW) });
      row += size;
    }
    if (row === first) row++;
    pos.set(r.key, { x: 0, y: start + Math.round(((first + row - 1) / 2) * ROW) });
    row += 0.3;
  }
  const marks: Mark[] = used.map((c, i) => ({
    x: Math.round(i * step),
    text: c === 0 ? "lead" : c === 1 ? "team" : `step ${c - 1}`,
  }));
  return { pos, width: widthOf(pos, fit), height: start + Math.ceil(row) * ROW, W: fit, marks };
}

export type LayoutName = "tree" | "stages";

export const SHAPES: Record<LayoutName, typeof tree> = { tree, stages };
