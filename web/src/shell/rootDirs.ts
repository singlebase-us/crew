// 根节点目录的读取节奏（用户 2026-12-02）：纯函数，`make web-test` 里测；请求在 `useRootDirs.ts`。
//
// 一个根节点 30 秒问一次 `/cwd`（两个 hc 子进程），比左栏本身的 3 秒轮询小两个数量级。

/** 根节点目录的读取间隔。 */
export const ROOT_DIR_MS = 30_000;

/** 这一轮该问哪些地址：去重，且离上次问过了 `ROOT_DIR_MS` 以上（没问过的立刻问）。 */
export function rootDirsDue(addresses: readonly string[], askedAt: ReadonlyMap<string, number>, now: number): string[] {
  const due: string[] = [];
  for (const address of addresses) {
    if (due.includes(address)) continue;
    const last = askedAt.get(address);
    if (last !== undefined && now - last < ROOT_DIR_MS) continue;
    due.push(address);
  }
  return due;
}

/**
 * 地址集合的内容键：`useRootDirs` 的 effect 靠它判断「根节点变了没有」。
 *
 * `/api/instances` 每 3 秒给一个新数组，按数组身份当依赖会让 effect 每轮重跑、把上一轮还在飞的答复丢掉
 * （评审 P3）。按内容比较就不受影响；顺序不算内容（同一个集合换个顺序还是同一批根节点）。
 */
export function rootDirsKey(addresses: readonly string[]): string {
  return JSON.stringify([...new Set(addresses)].sort());
}
