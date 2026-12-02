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
