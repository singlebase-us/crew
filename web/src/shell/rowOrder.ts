// 左栏的行顺序（PLAN §4.8 / §4.14）：员工列表和在岗树拖动、Alt+↑/↓ 调序后存下来（`i18n/prefs.ts`）。
//
// 记的是名字不是地址：地址在重启、`crew revive` 之后会变，名字不会；没有名字的实例用地址兜底
// （`itemKey`）。cookie 有 4 KB 上限，超了从尾部截掉（`ORDER_MAX` 留了余量）。
//
// 纯逻辑，`web-test` 直接测；读写 cookie 的 hook 在 `useRowOrder.ts`。

/** 「员工」一节的顺序（整列表一个 cookie）。 */
export const STAFF_ORDER_COOKIE = "crew-staff-order";
/** 「在岗」树的顺序：每个上级一组。顶层组的顺序也记在这里（`ROOT_ORDER_KEY`）。 */
export const INST_ORDER_COOKIE = "crew-inst-order";
/**
 * 顶层组（组头）的顺序在这份记录里的保留组键，项是各组头的键（`groupKey(parent)`）。
 * hc 的终端名和地址只含 `[a-z0-9_-]`（AGENTS.md 的 slug 规则），不会以 `@` 开头，
 * 所以这个保留键不会和真的上级组键撞上。
 */
export const ROOT_ORDER_KEY = "@roots";
/** 一个 cookie 最多写这么多个字符（4 KB 里给名字、其它 cookie 留余量）。 */
export const ORDER_MAX = 3000;

// 分隔符要选 `encodeURIComponent` 会转义的字符：它不转义 `~`，用 `~` 当分隔符时名字里带 `~`
// 的条目会被拆成两条。`,` 和 `|` 都会被转义成 %2C / %7C。
/** 条目之间的分隔符。 */
const TOKEN_SEP = ",";
/** 组与组之间的分隔符。 */
const GROUP_SEP = "|";

function decodeToken(token: string): string {
  try {
    return decodeURIComponent(token);
  } catch {
    // 坏掉的转义（例如手改过的 cookie）：跳过这个条目，不要整条顺序作废。
    return "";
  }
}

function encodeToken(value: string): string {
  return encodeURIComponent(value);
}

/** cookie 原文 → 顺序表；空条目和重复项丢掉，保留第一次出现的位置。 */
export function parseOrder(raw: string | null): string[] {
  if (raw === null) return [];
  const seen = new Set<string>();
  const out: string[] = [];
  for (const token of raw.split(TOKEN_SEP)) {
    const name = decodeToken(token);
    if (name === "" || seen.has(name)) continue;
    seen.add(name);
    out.push(name);
  }
  return out;
}

/** 顺序表 → cookie 值；空表给 `null`（调用方删 cookie）。超过 `limit` 时从尾部截掉。 */
export function serializeOrder(order: readonly string[], limit = ORDER_MAX): string | null {
  const kept: string[] = [];
  let size = 0;
  for (const name of order) {
    if (name === "") continue;
    const token = encodeToken(name);
    const add = token.length + (kept.length === 0 ? 0 : TOKEN_SEP.length);
    if (size + add > limit) break;
    kept.push(token);
    size += add;
  }
  return kept.length === 0 ? null : kept.join(TOKEN_SEP);
}

/**
 * 按记下的顺序排一遍 `present`：记过的按记录顺序在前，没记过的（新出现的）保持默认顺序排在
 * 后面，记过但已经不存在的丢掉。
 */
export function arrange(order: readonly string[], present: readonly string[]): string[] {
  const live = new Set(present);
  const out: string[] = [];
  const used = new Set<string>();
  for (const name of order) {
    if (!live.has(name) || used.has(name)) continue;
    used.add(name);
    out.push(name);
  }
  for (const name of present) {
    if (used.has(name)) continue;
    used.add(name);
    out.push(name);
  }
  return out;
}

/**
 * `arrange` 的对象版：按 `keyOf` 算出的键排序，返回排好的对象。
 *
 * 键相同的对象（两个上级终端同名、两个实例同名）一起按原来的先后留在同一个位置：
 * `arrange` 只留一个键，直接用它配 Map 会让后来的那个从列表里整个消失（评审 2026-12-08，P2-1）。
 */
export function arrangeByKey<T>(
  order: readonly string[],
  items: readonly T[],
  keyOf: (item: T) => string,
): T[] {
  const buckets = new Map<string, T[]>();
  for (const item of items) {
    const key = keyOf(item);
    const bucket = buckets.get(key);
    if (bucket === undefined) buckets.set(key, [item]);
    else bucket.push(item);
  }
  const out: T[] = [];
  const used = new Set<string>();
  for (const key of order) {
    const bucket = buckets.get(key);
    if (bucket === undefined || used.has(key)) continue;
    used.add(key);
    out.push(...bucket);
  }
  for (const [key, bucket] of buckets) {
    if (used.has(key)) continue;
    used.add(key);
    out.push(...bucket);
  }
  return out;
}

/** 把 `moving` 挪到 `target` 的前面（`after` 为真时是后面），返回按 `present` 展开的完整顺序。 */
export function moveRelative(
  order: readonly string[],
  present: readonly string[],
  moving: string,
  target: string,
  after: boolean,
): string[] {
  const list = arrange(order, present);
  if (moving === target) return list;
  const rest = list.filter((name) => name !== moving);
  const at = rest.indexOf(target);
  // 落点不在列表里（拖到别处）：顺序不变。
  if (at < 0) return list;
  rest.splice(after ? at + 1 : at, 0, moving);
  return rest;
}

/**
 * 从记录里删掉一项（员工被删除后顺手清掉 cookie 里的残留）：其余项的顺序不变。
 * 不改也能用（`arrange` 会跳过不存在的项），但残留会一直占着 cookie 的空间。
 */
export function dropFromOrder(
  order: readonly string[],
  name: string,
): string[] {
  return order.filter((item) => item !== name);
}

/**
 * 写回「每组一份顺序」的记录：只改 `group` 这一组，其余组原样保留。
 *
 * - `group === ROOT_ORDER_KEY`（拖的是组头）：`present` / `moving` / `target` 是组头的键，
 *   各组自己的实例顺序必须原样留着——不能拿组头的键去筛组，否则一次拖组头就把组内顺序全丢了。
 * - 否则（拖的是组内实例）：顺手清掉 `live` 里已经没有的组，但顶层组的顺序不受 `live`（组键）影响。
 */
export function moveInGroups(
  previous: ReadonlyMap<string, readonly string[]>,
  group: string,
  present: readonly string[],
  moving: string,
  target: string,
  after: boolean,
  live: readonly string[],
): Map<string, string[]> {
  const next = new Map<string, string[]>();
  const rootMove = group === ROOT_ORDER_KEY;
  for (const [key, items] of previous) {
    if (rootMove || key === ROOT_ORDER_KEY || live.includes(key)) next.set(key, [...items]);
  }
  next.set(group, moveRelative(previous.get(group) ?? [], present, moving, target, after));
  return next;
}

/** 在岗树里一条实例的键：有名字用名字，没有用地址（地址在重启后会变，所以只是兜底）。 */
export function itemKey(terminal: { name?: string | null; address?: string | null }): string {
  return terminal.name ?? terminal.address ?? "";
}

/** 一个上级组的键：上级终端没有名字（例如非 crew 的终端）时用地址。 */
export function groupKey(parent: { name?: string | null; address?: string | null } | null): string {
  if (parent === null) return "-";
  return parent.name ?? parent.address ?? "-";
}

/**
 * 组头的键，多一层容错：`parent.name` 缺失时沿用上一次见过的键（`seen` 是地址 → 键）。
 *
 * `hc list` 的全量列表某一次失败时，服务端把所有上级的 `name` 都填成 null（`src/hc/instances.rs`
 * 的 `parent_info`），`groupKey` 于是退回地址，这一轮所有组头都会回到默认顺序、下一轮再跳回来。
 * 记着上一次的键就不抖（评审 2026-12-08，P2-2）。
 */
export function stableGroupKey(
  parent: { name?: string | null; address?: string | null } | null,
  seen: ReadonlyMap<string, string>,
): string {
  if (parent === null) return "-";
  if (parent.name) return parent.name;
  const address = parent.address;
  if (address === null || address === undefined) return "-";
  return seen.get(address) ?? address;
}

/** cookie 原文 → 每组的顺序表。 */
export function parseGroups(raw: string | null): Map<string, string[]> {
  const groups = new Map<string, string[]>();
  if (raw === null) return groups;
  for (const chunk of raw.split(GROUP_SEP)) {
    const [groupToken, ...itemTokens] = chunk.split(TOKEN_SEP);
    const group = decodeToken(groupToken ?? "");
    if (group === "") continue;
    const items = groups.get(group) ?? [];
    for (const token of itemTokens) {
      const item = decodeToken(token);
      if (item === "" || items.includes(item)) continue;
      items.push(item);
    }
    groups.set(group, items);
  }
  return groups;
}

/** 每组的顺序表 → cookie 值；一组条目都没有时给 `null`。超过 `limit` 时从尾部截掉。 */
export function serializeGroups(
  groups: ReadonlyMap<string, readonly string[]>,
  limit = ORDER_MAX,
): string | null {
  const chunks: string[] = [];
  let size = 0;
  // 组头的顺序先写：cookie 超长时从尾部截，`@roots` 排在最后就会最先被丢掉（评审 2026-12-08，P2-3）。
  const ordered = [...groups].sort(([a], [b]) => (a === ROOT_ORDER_KEY ? -1 : b === ROOT_ORDER_KEY ? 1 : 0));
  for (const [group, items] of ordered) {
    if (group === "" || items.length === 0) continue;
    const chunk = [group, ...items].map(encodeToken).join(TOKEN_SEP);
    const add = chunk.length + (chunks.length === 0 ? 0 : GROUP_SEP.length);
    if (size + add > limit) break;
    chunks.push(chunk);
    size += add;
  }
  return chunks.length === 0 ? null : chunks.join(GROUP_SEP);
}
