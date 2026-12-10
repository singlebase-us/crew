// 改动视图的请求限流（PLAN §4.40.5，ADR 0011 §3.8）：serve 给 `/api/changes*` 同时只留 2 个名额，多的回 503，
// 所以页面这边先排好队，同时最多 `concurrency` 个在飞。规则：
// - 轮询类（摘要、详情、历史、commit 的文件）排在 diff、图片前面；
// - 同一个键已经在排队或在飞时，合并成一个请求；
// - 名额等底层回复到达才释放：调用方的 `signal` 不往下传（serve 收不到取消，名额要一直占到它回复），abort 只让
//   这个调用方拿到 AbortError；合并的请求一方 abort 不影响另一方；
// - 还在排队、所有调用方都 abort 了的请求直接出队，不再发出；已发出的则成了「孤儿」：照样占名额到回复，但不再
//   接受合并——调用方 abort 往往是因为换了版本（新 HEAD、新的增删数），同键的新请求要拿新数据，不能并进旧的。
// 不碰 DOM、不 import React，`source.test.ts` 直接测。

import type { ChangesSource } from "./source.ts";

export type RequestKind = "poll" | "diff";

interface Waiter<T> {
  resolve(value: T): void;
  reject(reason: unknown): void;
}

interface Job<T> {
  key: string;
  kind: RequestKind;
  run: () => Promise<T>;
  waiters: Set<Waiter<T>>;
  started: boolean;
}

export interface LimiterOptions {
  /** 同时在飞的请求数，默认 2（serve 的 `CHANGES_SLOTS`）。 */
  concurrency?: number;
  /** diff / 图片 503 后的等待；测试替换成立即返回。 */
  delay?: (milliseconds: number) => Promise<void>;
}

export interface Limiter {
  enqueue<T>(key: string, kind: RequestKind, signal: AbortSignal | undefined, run: () => Promise<T>): Promise<T>;
  /** diff、图片回 503 时隔 1 秒重试，最多试 3 次。 */
  retryBusy<T>(run: () => Promise<T>): Promise<T>;
}

export const RETRY_MS = 1000;
const ATTEMPTS = 3;

function abortError(): DOMException {
  return new DOMException("the request was aborted", "AbortError");
}

function busy(error: unknown): boolean {
  return typeof error === "object" && error !== null && (error as { status?: unknown }).status === 503;
}

export function createLimiter(options: LimiterOptions = {}): Limiter {
  const concurrency = options.concurrency ?? 2;
  const delay = options.delay ?? ((milliseconds: number) => new Promise<void>((resolve) => globalThis.setTimeout(resolve, milliseconds)));
  const queue: Job<unknown>[] = [];
  /** 可以合并进去的在飞请求（孤儿不在这里）。 */
  const active = new Map<string, Job<unknown>>();
  /** 在飞的请求数，含孤儿：名额按它算。 */
  let inFlight = 0;

  const pump = () => {
    while (inFlight < concurrency) {
      const job = queue.shift();
      if (job === undefined) return;
      job.started = true;
      inFlight += 1;
      active.set(job.key, job);
      const settle = (deliver: (waiter: Waiter<unknown>) => void) => {
        inFlight -= 1;
        if (active.get(job.key) === job) active.delete(job.key);
        const waiters = [...job.waiters];
        job.waiters.clear();
        for (const waiter of waiters) deliver(waiter);
        pump();
      };
      job.run().then(
        (value) => settle((waiter) => waiter.resolve(value)),
        (error: unknown) => settle((waiter) => waiter.reject(error)),
      );
    }
  };

  const enqueue = <T>(key: string, kind: RequestKind, signal: AbortSignal | undefined, run: () => Promise<T>): Promise<T> => {
    if (signal?.aborted === true) return Promise.reject(abortError());
    let job = (active.get(key) ?? queue.find((item) => item.key === key)) as Job<T> | undefined;
    if (job === undefined) {
      job = { key, kind, run, waiters: new Set(), started: false };
      const firstDiff = kind === "poll" ? queue.findIndex((item) => item.kind === "diff") : -1;
      queue.splice(firstDiff < 0 ? queue.length : firstDiff, 0, job as Job<unknown>);
    }
    const target = job;
    return new Promise<T>((resolve, reject) => {
      const onAbort = () => {
        target.waiters.delete(waiter);
        reject(abortError());
        if (target.waiters.size > 0) return;
        if (target.started) {
          if (active.get(target.key) === target) active.delete(target.key);
        } else {
          const index = queue.indexOf(target as Job<unknown>);
          if (index >= 0) queue.splice(index, 1);
        }
      };
      const waiter: Waiter<T> = {
        resolve: (value) => {
          signal?.removeEventListener("abort", onAbort);
          resolve(value);
        },
        reject: (reason) => {
          signal?.removeEventListener("abort", onAbort);
          reject(reason);
        },
      };
      target.waiters.add(waiter);
      signal?.addEventListener("abort", onAbort, { once: true });
      pump();
    });
  };

  const retryBusy = async <T>(run: () => Promise<T>): Promise<T> => {
    for (let attempt = 1; ; attempt += 1) {
      try {
        return await run();
      } catch (error) {
        if (!busy(error) || attempt >= ATTEMPTS) throw error;
        await delay(RETRY_MS);
      }
    }
  };

  return { enqueue, retryBusy };
}

/**
 * 套一层限流（`limiter.ts`）：同时最多 `concurrency` 个请求，轮询类排在 diff、图片前面，同一请求合并；diff、图片
 * 回 503 时重试。调用方的 `signal` 只交给限流层，不传给底层（名额要占到 serve 回复为止）。
 */
export function limitedSource(source: ChangesSource, options: LimiterOptions = {}): ChangesSource {
  const { enqueue, retryBusy } = createLimiter(options);
  const key = (...parts: unknown[]) => JSON.stringify(parts);
  return {
    list: (signal) => enqueue(key("list"), "poll", signal, () => source.list()),
    detail: (address, signal) => enqueue(key("detail", address), "poll", signal, () => source.detail(address)),
    log: (address, skip, limit, signal) => enqueue(key("log", address, skip, limit), "poll", signal, () => source.log(address, skip, limit)),
    commitFiles: (address, sha, signal) => enqueue(key("files", address, sha), "poll", signal, () => source.commitFiles(address, sha)),
    diff: (address, request, signal) =>
      enqueue(key("diff", address, request.path, request.orig, request.commit, request.staged), "diff", signal, () =>
        retryBusy(() => source.diff(address, request)),
      ),
    image: (address, request, signal) =>
      enqueue(key("image", address, request.path, request.orig, request.commit, request.staged, request.side), "diff", signal, () =>
        retryBusy(() => source.image(address, request)),
      ),
  };
}
