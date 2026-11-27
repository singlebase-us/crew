// 记忆页的纯函数：字数计数、注入成本、编辑时要发哪些字段（PLAN §4.19 MI4）。
//
// 不引 React，`make web-test` 直接用 node --test 跑 `memoryForm.test.ts`。字数一律按 Unicode
// 码点数（`Array.from`），与 Rust 侧 `str::chars().count()` 一致，计数和服务端的判定才对得上。

import type { MemoryPatch, SimilarCandidate } from "../api/types.ts";
import type { Msg } from "../i18n/core.ts";

export interface MemoryLimits {
  /** 标题上限（`limits.memory_title_chars`）。 */
  title: number;
  /** 有标题的条目的正文上限（`limits.memory_entry_chars`）。 */
  entry: number;
  /** 没有标题的条目的正文上限（`limits.memory_untitled_chars`）。 */
  untitled: number;
  /** 注入成本上限（`limits.memory_inject_chars`）。 */
  inject: number;
  /** 条数上限（`limits.memory_entries`）。 */
  entries: number;
}

/** 与 `src/memory/mod.rs` 的常量一致；拉到 `/api/meta` 后以它为准。 */
export const DEFAULT_MEMORY_LIMITS: MemoryLimits = {
  title: 60,
  entry: 800,
  untitled: 300,
  inject: 6000,
  entries: 80,
};

export function chars(text: string): number {
  return Array.from(text).length;
}

export interface Count {
  n: number;
  max: number;
  over: boolean;
}

/** 标题计数：去掉首尾空白再数（服务端存的是 trim 过的标题）。 */
export function titleCount(title: string, max: number): Count {
  const n = chars(title.trim());
  return { n, max, over: n > max };
}

/** 正文计数：有标题按 `entry` 上限，没有标题按 `untitled` 上限。 */
export function textCount(text: string, titled: boolean, limits: MemoryLimits): Count {
  const n = chars(text.trim());
  const max = titled ? limits.entry : limits.untitled;
  return { n, max, over: n > max };
}

export interface CostRow {
  title: string | null;
  text: string;
  pinned: boolean;
}

/** 一条记忆的注入成本：有标题且没置顶按标题算，其余按正文算（`Entry::inject_chars`）。 */
export function injectCost(row: CostRow): number {
  return row.title !== null && !row.pinned ? chars(row.title) : chars(row.text);
}

export interface Usage {
  entries: number;
  cost: number;
  /** 条数或注入成本已到上限：再加会被拒。 */
  full: boolean;
}

export function memoryUsage(rows: readonly CostRow[], limits: MemoryLimits): Usage {
  const cost = rows.reduce((sum, row) => sum + injectCost(row), 0);
  return { entries: rows.length, cost, full: rows.length >= limits.entries || cost >= limits.inject };
}

/** 新增前的本地校验：返回要显示的提示，`null` 表示可以提交（超长仍交给服务端拒）。 */
export function addProblem(title: string, text: string): Msg | null {
  if (title.trim() === "") return "Write a one-line title first: when it applies and what to do.";
  if (text.trim() === "") return "Write the details first, then click \"Add\".";
  return null;
}

/** 新增记忆的请求体。**不带 `project`**：新增一律进全局记忆（服务端缺省就是全局）。 */
export interface AddBody {
  title: string;
  text: string;
  not_same_as?: string[];
}

/** 按新增表单的三个输入拼请求体；`notSame` 为 null 是普通新增。 */
export function buildAdd(title: string, text: string, notSame: string[] | null = null): AddBody {
  const body: AddBody = { title: title.trim(), text: text.trim() };
  if (notSame !== null) body.not_same_as = notSame;
  return body;
}

export interface EditBase {
  title: string | null;
  text: string;
}

export type EditPlan =
  | { kind: "problem"; msg: Msg }
  | { kind: "unchanged" }
  | { kind: "patch"; patch: MemoryPatch };

/**
 * 编辑弹层要发给 `PUT …/memory/<id>` 的字段：只发改了的。标题一旦设了就不能清空（服务端
 * 也会拒，这里先挡住，免得白跑一趟）；没有标题的条目留空表示继续不设标题。
 */
export function editPlan(base: EditBase, title: string, text: string): EditPlan {
  const nextTitle = title.trim();
  const nextText = text.trim();
  if (nextText === "") return { kind: "problem", msg: "The text cannot be empty; use \"Retire\" to remove it." };
  if (base.title !== null && nextTitle === "") {
    return { kind: "problem", msg: "A title cannot be cleared once set; write a new title instead." };
  }
  const patch: MemoryPatch = {};
  if (nextTitle !== "" && nextTitle !== base.title) patch.title = nextTitle;
  if (nextText !== base.text) patch.text = nextText;
  return Object.keys(patch).length === 0 ? { kind: "unchanged" } : { kind: "patch", patch };
}

/** 「仍然新增」：把全部候选 id 作为 `not_same_as`（漏一个服务端照样拒）。 */
export function notSameAs(candidates: readonly SimilarCandidate[]): string[] {
  return candidates.map((c) => c.id);
}
