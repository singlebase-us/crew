// 工作区布局的存储原文（PLAN §4.26「布局持久化」）：v1 格式、读坏了回空工作区、只存最近用过的 12 个标签页
// （交互模型 v2 S2：内存里不设上限）、超预算再从最久没看的标签页起不存。纯函数；读写存储在视图（`workspace/view/useWorkspace.ts`）里。
//
// v1：
//   {"v":1,"active":"s1","mru":["s1","s3"],"sheets":[{"id":"s1","f":"p2","n":<节点>}, …]}
//   标签页可以带 `t`：用户起的名字（用户 2026-12-02）；没有这个键就是自动名字（旧 cookie 照样读得出来）。
//   标签页可以带 `p: true`：固定在标签栏最左边（同一天，照 VS Code）；没有这个键就是没固定。
//   标签页可以带 `pv: true`：预览标签（用户 2026-12-02，同 VS Code 的 enablePreview）；没有这个键就是常驻
//   （旧 cookie 一样读得出来）。恢复时全局最多留一个预览。
//   节点：拆分 {"d":"r"|"c","r":0.1–0.9,"a":<节点>,"b":<节点>}
//         叶子 {"id","c":"t","addr","name"} | {"id","c":"flow"} | {"id","c":"staff","name"} | {"id","c":"settings"} | {"id","c":"changes","addr","name"}
//         （员工页每个员工一个，同一份 cookie 里可以有多个 staff 叶子；旧版 crew 读到多个时按它的旧内容键去重、留第一个）
// `f` 是这个标签页聚焦的面板，`mru` 是最近用过的标签页（预算不够时按它从后往前丢）。设置跳到的那一节不存。
// 以后改格式：加 `migrate` 的分支（v1 → v2），旧 cookie 照样读得出来。

import type { Content, Sheet, Workspace } from "./sheets.ts";
import { cleanTitle, contentKey, EMPTY_WORKSPACE, MAX_PANES, placementOf, STORED_SHEETS } from "./sheets.ts";
import { clampRatio, keepLeaves, leaves, type PaneNode } from "./tree.ts";

/** 序列化后超过这么多字节，就从最久没看的标签页起不存（内存里照常）。 */
export const COOKIE_BUDGET = 3000;

/** FNV-1a 32 位，十六进制：cookie 名按项目根分开，本机与 WSL 里的 crew 不串地址。 */
export function fnv1a32(text: string): string {
  let hash = 0x811c9dc5;
  for (const byte of new TextEncoder().encode(text)) {
    hash ^= byte;
    hash = Math.imul(hash, 0x01000193) >>> 0;
  }
  return hash.toString(16).padStart(8, "0");
}

export function cookieName(projectRoot: string): string {
  return `crew-ws-${fnv1a32(projectRoot)}`;
}

type Json = null | boolean | number | string | Json[] | { [key: string]: Json };

function nodeJson(node: PaneNode<Content>): Json {
  if (node.type === "split") return { d: node.dir, r: Math.round(node.ratio * 1000) / 1000, a: nodeJson(node.a), b: nodeJson(node.b) };
  const c = node.content;
  switch (c.kind) {
    case "term":
      return { id: node.id, c: "t", addr: c.address, name: c.name };
    case "flow":
      return { id: node.id, c: "flow" };
    case "staff":
      return { id: node.id, c: "staff", name: c.name };
    case "settings":
      return { id: node.id, c: "settings" };
    case "changes":
      return { id: node.id, c: "changes", addr: c.address, name: c.name };
  }
}

function sheetJson(sheet: Sheet): Json {
  // `t` 是用户起的名字（用户 2026-12-02）：旧 cookie 没有这个键，读回来就是 `null`（自动名字）。
  const json: { [key: string]: Json } = { id: sheet.id, f: sheet.focus, n: nodeJson(sheet.root) };
  if (sheet.title !== null) json["t"] = sheet.title;
  // `p` 是固定（用户 2026-12-02）：没有这个键就是没固定。
  if (sheet.pinned) json["p"] = true;
  // `pv` 是预览标签（用户 2026-12-02）：没有这个键就是常驻。
  if (sheet.preview) json["pv"] = true;
  return json;
}

/**
 * 序列化成 cookie 值（已经 `encodeURIComponent`）。只存「最近用过」的前 `STORED_SHEETS` 个标签页（当前标签页总在
 * 里面）；超过 `COOKIE_BUDGET` 时再按「最近用过」从最久没看的标签页起去掉，当前标签页总留着；当前标签页自己都放不下
 * 时返回空工作区的值。存下来的标签页保持标签栏里的顺序。
 */
export function serialize(ws: Workspace): string {
  let kept = ws.recent.filter((id) => ws.sheets.some((sheet) => sheet.id === id));
  for (const sheet of ws.sheets) if (!kept.includes(sheet.id)) kept.push(sheet.id);
  if (ws.active !== null && kept.includes(ws.active)) kept = [ws.active, ...kept.filter((id) => id !== ws.active)];
  kept = kept.slice(0, STORED_SHEETS);
  for (;;) {
    const sheets = ws.sheets.filter((sheet) => kept.includes(sheet.id));
    const active = sheets.some((sheet) => sheet.id === ws.active) ? ws.active : (kept[0] ?? null);
    const value = encodeURIComponent(JSON.stringify({ v: 1, active, mru: kept, sheets: sheets.map(sheetJson) }));
    if (value.length <= COOKIE_BUDGET || kept.length === 0) return value;
    const drop = [...kept].reverse().find((id) => id !== ws.active) ?? kept[kept.length - 1];
    kept = kept.filter((id) => id !== drop);
  }
}

const isRecord = (value: unknown): value is Record<string, unknown> =>
  typeof value === "object" && value !== null && !Array.isArray(value);

const str = (value: unknown): string | null => (typeof value === "string" && value !== "" ? value : null);

/** 读一个节点；任何一处不对就整页不要（返回 `null`），不去猜。 */
function readNode(value: unknown, ids: Set<string>): PaneNode<Content> | null {
  if (!isRecord(value)) return null;
  if (value["d"] === "r" || value["d"] === "c") {
    const a = readNode(value["a"], ids);
    const b = readNode(value["b"], ids);
    if (a === null || b === null) return null;
    const ratio = typeof value["r"] === "number" ? clampRatio(value["r"]) : 0.5;
    return { type: "split", dir: value["d"], ratio, a, b };
  }
  const id = str(value["id"]);
  if (id === null || ids.has(id)) return null;
  ids.add(id);
  let content: Content | null = null;
  switch (value["c"]) {
    case "t": {
      const address = str(value["addr"]);
      if (address !== null) content = { kind: "term", address, name: str(value["name"]) };
      break;
    }
    case "flow":
      content = { kind: "flow" };
      break;
    case "staff": {
      const name = str(value["name"]);
      if (name !== null) content = { kind: "staff", name };
      break;
    }
    case "settings":
      content = { kind: "settings", section: null };
      break;
    case "changes": {
      const address = str(value["addr"]);
      if (address !== null) content = { kind: "changes", address, name: str(value["name"]), pick: null };
      break;
    }
  }
  return content === null ? null : { type: "leaf", id, content };
}

/** 各版本 → 当前的工作区；不认识的版本返回 `null`。 */
export function migrate(raw: unknown): Workspace | null {
  if (!isRecord(raw) || raw["v"] !== 1 || !Array.isArray(raw["sheets"])) return null;
  const ids = new Set<string>();
  const sheetIds = new Set<string>();
  const keys = new Set<string>();
  const sheets: Sheet[] = [];
  for (const entry of raw["sheets"].slice(0, STORED_SHEETS)) {
    if (!isRecord(entry)) continue;
    const id = str(entry["id"]);
    const root = readNode(entry["n"], ids);
    if (id === null || sheetIds.has(id) || root === null) continue;
    // 恢复时把这一页截到能要的格子，而不是整页丢掉（WK5 评审：一页 9 格时丢掉它，只有一页的工作区就空了）。
    // 整页标签页（员工页 / 设置）只留那一格——拆分把它和终端混在一起是坏掉的布局，恢复时修回来；
    // 分屏页最多 8 格，和前面撞了内容键的格子（同一终端全工作区只开一次）不要。
    const panes = leaves(root);
    // 内容键与模型同一个（员工页是 `staff:<名字>`：多个员工页都留得下，同一个员工只留第一个）。
    const keysOf = (leaf: (typeof panes)[number]) => contentKey(leaf.content);
    const first = panes[0];
    const page = first !== undefined && placementOf(first.content.kind) === "sheet";
    const keep = new Set<string>();
    for (const leaf of panes) {
      if (page) {
        if (keep.size === 0 && !keys.has(keysOf(leaf)) && placementOf(leaf.content.kind) === "sheet") keep.add(leaf.id);
        continue;
      }
      const key = keysOf(leaf);
      if (keep.size >= MAX_PANES || keys.has(key)) continue;
      if ([...keep].some((leafId) => keysOf(panes.find((candidate) => candidate.id === leafId) ?? leaf) === key)) continue;
      keep.add(leaf.id);
    }
    const kept = panes.filter((leaf) => keep.has(leaf.id));
    const pruned = keepLeaves(root, keep);
    if (pruned === null || kept.length === 0) continue;
    for (const leaf of kept) keys.add(keysOf(leaf));
    sheetIds.add(id);
    const focus = str(entry["f"]);
    const title = str(entry["t"]);
    sheets.push({
      id,
      root: pruned,
      focus: focus !== null && kept.some((leaf) => leaf.id === focus) ? focus : (kept[0]?.id ?? id),
      title: title === null ? null : cleanTitle(title),
      pinned: entry["p"] === true,
      preview: entry["pv"] === true,
    });
  }
  if (sheets.length === 0) return EMPTY_WORKSPACE;
  // 预览标签全局最多一个（`open` 维护这个不变式）：手改的 cookie 里有两个，只留第一个。
  let seenPreview = false;
  const single = sheets.map((sheet) => {
    if (!sheet.preview) return sheet;
    if (seenPreview) return { ...sheet, preview: false };
    seenPreview = true;
    return sheet;
  });
  // 固定页必须排在 `sheets` 最前面（`canMoveSheet` / `pinnedCount` 按「前 N 个是固定页」算）：应用自己
  // 维护得住，只有手改 cookie 会破，恢复时按稳定排序修回来（评审 P3）。
  const ordered = [...single.filter((sheet) => sheet.pinned), ...single.filter((sheet) => !sheet.pinned)];
  const mru = Array.isArray(raw["mru"]) ? raw["mru"].filter((id): id is string => typeof id === "string" && sheetIds.has(id)) : [];
  const recent = [...new Set([...mru, ...ordered.map((sheet) => sheet.id)])];
  const wanted = str(raw["active"]);
  const active = wanted !== null && sheetIds.has(wanted) ? wanted : (recent[0] ?? null);
  // 新 id 接着最大的序号往后排，不和恢复出来的撞。
  const numbers = [...sheetIds, ...ids].map((id) => Number(id.slice(1))).filter((n) => Number.isInteger(n));
  const seq = Math.max(0, ...numbers) + 1;
  return { sheets: ordered, active, recent: active === null ? recent : [active, ...recent.filter((id) => id !== active)], seq };
}

/** 读 cookie 值（没解码的）：坏了、版本不认识都回空工作区，不报错。 */
export function deserialize(value: string | null): Workspace {
  if (value === null || value === "") return EMPTY_WORKSPACE;
  try {
    return migrate(JSON.parse(decodeURIComponent(value))) ?? EMPTY_WORKSPACE;
  } catch {
    return EMPTY_WORKSPACE;
  }
}
