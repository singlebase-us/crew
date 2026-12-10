// 整页改动页里取回的 diff / 图片（crew-rs#435）：再展开同一个文件时先把上次的画出来，不闪「载入中」、不跳。
//
// 后端没有给内容版本（blob id / etag），「状态列 + 增删数」相同不代表内容相同（同一行换个写法、二进制文件），
// 所以缓存只用来**显示**，不用来跳过请求：
// - 未提交的改动：每次展开、版本变了、点「刷新」都重取一次；回来之前显示缓存里的那份（哪怕是旧版本），回来后
//   就地换掉（stale-while-revalidate）；
// - 提交里的文件不会变：命中就不再取。
// 一个文件（地址、路径、旧路径、commit、暂存与否，图片再加哪一侧）只留最新的一份；总字节数有上限，超了按最久
// 没用的先丢（LRU）。由 `ChangesPage` 按页面实例持有，标签页关掉、换 agent 重挂时一起释放。

export class VersionedCache<T> {
  private readonly entries = new Map<string, { version: string; value: T; bytes: number }>();
  private total = 0;
  private readonly maxBytes: number;
  private readonly sizeOf: (value: T) => number;

  constructor(maxBytes: number, sizeOf: (value: T) => number) {
    this.maxBytes = maxBytes;
    this.sizeOf = sizeOf;
  }

  /** 这个文件最近一次取回的那份（任何版本）；读一次算「用过」，挪到 LRU 的最新端。 */
  peek(identity: string): { version: string; value: T } | undefined {
    const entry = this.entries.get(identity);
    if (entry === undefined) return undefined;
    this.entries.delete(identity);
    this.entries.set(identity, entry);
    return { version: entry.version, value: entry.value };
  }

  set(identity: string, version: string, value: T): void {
    this.drop(identity);
    const bytes = this.sizeOf(value);
    // 单份就超过上限的不留：留下它会把别的全挤掉。
    if (bytes > this.maxBytes) return;
    this.entries.set(identity, { version, value, bytes });
    this.total += bytes;
    for (const [oldest] of this.entries) {
      if (this.total <= this.maxBytes) break;
      this.drop(oldest);
    }
  }

  get size(): number {
    return this.entries.size;
  }

  get bytes(): number {
    return this.total;
  }

  private drop(identity: string): void {
    const entry = this.entries.get(identity);
    if (entry === undefined) return;
    this.entries.delete(identity);
    this.total -= entry.bytes;
  }
}

/**
 * 这一次要不要发请求、回来之前先显示什么。`requestKey` 为 `null` 时不发；不为 `null` 时它变了就重取（`usePolled`
 * 的键）。`generation` 是页面「刷新」按的次数。
 */
export function cachePlan<T>(input: {
  identity: string | null;
  commit: string | null;
  version: string;
  generation: number;
  cached: { version: string; value: T } | undefined;
}): { requestKey: string | null; stale: T | undefined } {
  const { identity, commit, version, generation, cached } = input;
  if (identity === null) return { requestKey: null, stale: undefined };
  // 提交里的文件内容固定：同一版本取过就不再取。
  if (commit !== null && cached !== undefined && cached.version === version) return { requestKey: null, stale: cached.value };
  return {
    requestKey: JSON.stringify([identity, version, commit === null ? generation : 0]),
    stale: cached?.value,
  };
}

/** diff 大约占多少字节（行文本按 UTF-16 算两倍）。 */
export function diffBytes(diff: { hunks: readonly { rows: readonly { text: string }[] }[] }): number {
  let bytes = 256;
  for (const hunk of diff.hunks) for (const row of hunk.rows) bytes += 32 + row.text.length * 2;
  return bytes;
}

/** 图片一侧大约占多少字节（base64 字符串）。 */
export function imageBytes(blob: { data: string | null }): number {
  return 256 + (blob.data?.length ?? 0) * 2;
}
