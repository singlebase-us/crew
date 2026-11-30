// 左栏的行顺序（PLAN §4.8 / §4.14）：员工列表和在岗树拖动、Alt+↑/↓ 调序后存 cookie。
//
// 存 cookie 不存 localStorage：桌面外壳每次 `--port 0` 换端口，换了源 localStorage 就读不到
// （和左栏宽度、终端设置、界面语言同一个理由）。
//
// 记的是名字不是地址：地址在重启、`crew revive` 之后会变，名字不会；没有名字的实例用地址兜底
// （`itemKey`）。cookie 有 4 KB 上限，超了从尾部截掉（`ORDER_MAX` 留了余量）。
//
// 纯逻辑，`web-test` 直接测；读写 cookie 的 hook 在 `useRowOrder.ts`。

/** 「员工」一节的顺序（整列表一个 cookie）。 */
export const STAFF_ORDER_COOKIE = "crew-staff-order";
/** 「在岗」树的顺序：每个上级一组。 */
export const INST_ORDER_COOKIE = "crew-inst-order";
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
export function dropFromOrder(order: readonly string[], name: string): string[] {
  return order.filter((item) => item !== name);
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
  for (const [group, items] of groups) {
    if (group === "" || items.length === 0) continue;
    const chunk = [group, ...items].map(encodeToken).join(TOKEN_SEP);
    const add = chunk.length + (chunks.length === 0 ? 0 : GROUP_SEP.length);
    if (size + add > limit) break;
    chunks.push(chunk);
    size += add;
  }
  return chunks.length === 0 ? null : chunks.join(GROUP_SEP);
}
