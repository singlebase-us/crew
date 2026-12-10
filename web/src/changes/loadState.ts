// 改动视图读取状态的纯函数（PLAN §4.40.5）：历史的请求键、轮询失败后留什么。不 import React、不碰 DOM，
// `source.test.ts` 直接测；`useChanges.ts` 只把它们接进 hook。

import type { ChangesDetail, ChangesSummary } from "../api/types.ts";
import type { Load } from "./model.ts";

/**
 * 历史（`log`）的请求键：地址 + 详情的 `head` + `limit`。HEAD 变了或 `limit` 变大才换键重取，不定时轮询。
 * `head` 为 `null`（unborn，或还没成功读过详情）时不取。
 */
export function historyKey(address: string | null, head: string | null, limit: number): string | null {
  return address === null || head === null ? null : `${address}\n${head}\n${limit}`;
}

/**
 * 历史键里用的 `head`：详情这次成功就记下并用它；失败、载入中、没取（实例记了 `budget`）时沿用这个地址上一次
 * 成功的，免得历史跟着详情的起落来回重取。`remembered` 由调用方按组件实例持有。
 */
export function successfulHead(remembered: Map<string, string | null>, address: string, detail: Load<ChangesDetail> | null): string | null {
  if (detail !== null && detail.kind === "ready" && detail.data.address === address) remembered.set(address, detail.data.head);
  return remembered.get(address) ?? null;
}

/**
 * 一次请求失败后的状态。轮询回 503（serve 的名额满了）：留着原样，不记错误行，下一轮再问；其余失败：同一个键上
 * 已有数据就留着并记 `stale`，没有就是错误。返回 `null` 表示不改。
 */
export function failedLoad<T>(prev: Load<T> | null, error: unknown, poll: boolean): Load<T> | null {
  const status = typeof error === "object" && error !== null ? (error as { status?: unknown }).status : undefined;
  if (poll && status === 503) return null;
  return prev !== null && prev.kind === "ready" ? { ...prev, stale: error } : { kind: "error", error };
}

/**
 * 比较用的 worktree 根：后端 detail 的 `worktree` 已是绝对路径，这里只抹掉写法差异（`\` 与 `/`、重复或末尾的
 * 分隔符、Windows 盘符大小写），不猜 cwd 前缀。
 */
export function worktreeRoot(path: string): string {
  const slashed = path.replace(/\\/g, "/").replace(/\/{2,}/g, "/");
  const trimmed = slashed.length > 1 ? slashed.replace(/\/+$/, "") : slashed;
  return /^[A-Za-z]:/.test(trimmed) ? trimmed.charAt(0).toLowerCase() + trimmed.slice(1) : trimmed;
}

/**
 * 右栏换了聚焦实例、新实例的详情还没回来时，先接着显示哪一份（crew-rs#438）。`shown` 是右栏最近一次拿到的
 * 详情，`knownRoot` 是新实例上次详情给的 worktree 根（没见过为 `undefined`），`known` 是改动列表里新实例的摘要。
 * - 根已知且相同：内容本来就一样，留着上一份，但按新实例改写（地址、名字、文件数取新实例的），标题、「打开整页」、
 *   点文件 / 提交、历史请求都跟新实例走；
 * - 其余一律返回 `null`，照旧「载入中」。根还不知道时不靠分支猜：左栏列的是所有项目的实例，两个仓库都在 `main`
 *   时分支名相同却不是同一个 worktree；要按「同项目 + 同分支」判断得知道项目，而改动列表的摘要里没有项目
 *   （只有详情有），项目未知就按不同处理。
 */
export function heldDetail(
  address: string,
  shown: ChangesDetail | null,
  knownRoot: string | undefined,
  known: ChangesSummary | undefined,
): ChangesDetail | null {
  if (shown === null || shown.address === address || knownRoot === undefined) return null;
  if (worktreeRoot(knownRoot) !== worktreeRoot(shown.worktree)) return null;
  const summary = known !== undefined && known.address === address ? known : undefined;
  return { ...shown, ...summary, address };
}

/** 右栏按组件实例记住的东西：最近一次拿到的详情、各地址上次详情给的 worktree 根。 */
export interface RailMemory {
  shown: ChangesDetail | null;
  roots: Map<string, string>;
}

/**
 * 渲染时调用：新实例自己的详情（`fresh`）到了就记下它和它的 worktree 根、返回 `null`（直接画它）；没到时按
 * `heldDetail` 选要先显示的那份。只记真拿到的详情，不记改写出来的那份（否则下一次渲染会把它当成新实例自己的）。
 * 同样的输入重复调用结果相同。
 */
export function railHold(memory: RailMemory, address: string | null, fresh: ChangesDetail | null, known: ChangesSummary | undefined): ChangesDetail | null {
  if (fresh !== null) {
    memory.roots.set(fresh.address, fresh.worktree);
    memory.shown = fresh;
    return null;
  }
  return address === null ? null : heldDetail(address, memory.shown, memory.roots.get(address), known);
}

/**
 * 右栏里按 worktree 走的状态（历史的请求键、已加载到多少条、`History` 的挂载键）用的范围：知道 worktree 根就用它，
 * 同 worktree 的实例之间切换时不换键、不重取、不重挂；不知道时退回地址。
 */
export function railScope(address: string, root: string | undefined): string {
  return root === undefined ? `address:${address}` : `worktree:${worktreeRoot(root)}`;
}
