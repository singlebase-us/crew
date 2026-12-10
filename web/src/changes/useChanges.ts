// worktree 改动的读取与轮询（ADR 0011 §3.8 / §3.11）：10 秒一次，页面藏起来（`document.hidden`）时停、回来时
// 立刻补一次；上一次没回来就跳过这一轮；换对象（地址、commit、文件）时取消在飞的旧请求，旧结果不会盖到新对象上。
// 服务端没有这组接口（404）时停下不再问（`unavailable`），不在每 10 秒白发一次。

import { createContext, useCallback, useContext, useEffect, useLayoutEffect, useRef, useState } from "react";
import { HttpError } from "../api/client";
import type { ChangesDetail, ChangesList, CommitFiles, CommitLog, FileDiff, ImageBlob } from "../api/types";
import { cachePlan, type VersionedCache } from "./diffCache";
import type { Load } from "./model";
import { failedLoad, historyKey } from "./loadState";
import { type DiffRequest, useChangesSource } from "./source";

export const POLL_MS = 10_000;

const missing = (err: unknown) => err instanceof HttpError && err.status === 404;

interface Options {
  /** 每 `POLL_MS` 重取一次。 */
  poll: boolean;
  /** 404 当成「没有这组接口」（停止轮询）；否则当成普通错误（详情：实例已下岗）。 */
  missingIsUnavailable: boolean;
}

export interface Polled<T> {
  load: Load<T>;
  /** 立刻重取（取消在飞的那一次）。 */
  refresh(): void;
}

/** `key` 为 `null` 时不取（侧栏收起、没有选中项）；`key` 变了就从「载入中」重新开始。 */
function usePolled<T>(key: string | null, fetch: (signal: AbortSignal) => Promise<T>, options: Options): Polled<T> {
  const [result, setResult] = useState<{ key: string; load: Load<T> } | null>(null);
  const load: Load<T> = result !== null && result.key === key ? result.load : { kind: "loading" };
  const fetchRef = useRef(fetch);
  const loadRef = useRef(load);
  useLayoutEffect(() => {
    fetchRef.current = fetch;
    loadRef.current = load;
  });
  const inFlight = useRef<AbortController | null>(null);
  const { poll, missingIsUnavailable } = options;

  const run = useCallback(() => {
    if (key === null || inFlight.current !== null) return;
    const controller = new AbortController();
    inFlight.current = controller;
    fetchRef.current(controller.signal)
      .then(
        (data) => {
          if (!controller.signal.aborted) setResult({ key, load: { kind: "ready", data, stale: null } });
        },
        (err: unknown) => {
          if (controller.signal.aborted) return;
          if (missingIsUnavailable && missing(err)) {
            setResult({ key, load: { kind: "unavailable" } });
            return;
          }
          // 同一请求键上一次的数据留着，另记一次错误；轮询的 503 什么都不改（`loadState.ts`）。
          setResult((prev) => {
            const next = failedLoad(prev?.key === key ? prev.load : null, err, poll);
            return next === null ? prev : { key, load: next };
          });
        },
      )
      .finally(() => {
        if (inFlight.current === controller) inFlight.current = null;
      });
  }, [key, missingIsUnavailable, poll]);

  useLayoutEffect(() => {
    setResult((prev) => (prev?.key === key ? prev : null));
    run();
    return () => {
      inFlight.current?.abort();
      inFlight.current = null;
    };
  }, [run]);

  useEffect(() => {
    if (!poll || key === null) return;
    const tick = () => {
      const now = loadRef.current;
      // 404 之后不再问：没有这组接口（`unavailable`），或这个实例已经下岗（详情 404，ADR 0011 §3.10「停止轮询」）。
      // 手动「刷新」照样能再问一次。
      const gone = now.kind === "unavailable" || (now.kind === "error" && missing(now.error)) || (now.kind === "ready" && missing(now.stale));
      if (document.hidden || gone) return;
      run();
    };
    const id = window.setInterval(tick, POLL_MS);
    document.addEventListener("visibilitychange", tick);
    return () => {
      window.clearInterval(id);
      document.removeEventListener("visibilitychange", tick);
    };
  }, [poll, key, run]);

  const refresh = useCallback(() => {
    inFlight.current?.abort();
    inFlight.current = null;
    run();
  }, [run]);

  return { load, refresh };
}

/** 本项目全部实例的摘要（左栏徽标、侧栏的项目汇总）。 */
export function useChangesList(): Polled<ChangesList> {
  const source = useChangesSource();
  return usePolled("list", (signal) => source.list(signal), { poll: true, missingIsUnavailable: true });
}

/** 一个实例的详情；`address` 为 `null` 时不取（侧栏收起或没有聚焦终端）。 */
export function useChangesDetail(address: string | null): Polled<ChangesDetail> {
  const source = useChangesSource();
  return usePolled(address, (signal) => source.detail(address ?? "", signal), { poll: true, missingIsUnavailable: false });
}

/**
 * 分支历史的前 `limit` 条（侧栏「历史」）。不定时轮询：键里带详情的 `head`（`loadState.ts::historyKey`），HEAD
 * 变了或「加载更多」加大 `limit` 才重取前 `limit` 条——不在前端拼页，免得两次之间有新提交时错位重复。
 * 键里不放地址而放 `scope`（`loadState.ts::railScope`）：同一个 worktree 的实例之间切换不重取（crew-rs#438），
 * 请求照样发给 `address`。
 */
export function useCommitLog(address: string | null, scope: string, head: string | null, limit: number): Polled<CommitLog> {
  const source = useChangesSource();
  return usePolled(historyKey(address === null ? null : scope, head, limit), (signal) => source.log(address ?? "", 0, limit, signal), {
    poll: false,
    missingIsUnavailable: false,
  });
}

/** 某个 commit 改了哪些文件；`sha` 为 `null`（看的是未提交的改动）时不取。commit 不会变，不轮询。 */
export function useCommitFiles(address: string, sha: string | null): Polled<CommitFiles> {
  const source = useChangesSource();
  return usePolled(sha === null ? null : `${address}\n${sha}`, (signal) => source.commitFiles(address, sha ?? "", signal), {
    poll: false,
    missingIsUnavailable: false,
  });
}

/** 整页改动页持有的缓存（`ChangesPage` 提供）；没有提供时（侧栏之类）不缓存。 */
export interface DiffCaches {
  diffs: VersionedCache<FileDiff>;
  images: VersionedCache<ImageBlob>;
  /** 页面「刷新」按的次数：变了，展开着的未提交文件都重取（`diffCache.ts::cachePlan`）。 */
  generation: number;
}
export const DiffCacheContext = createContext<DiffCaches | null>(null);

/**
 * 取一个文件的 diff / 图片，规则见 `diffCache.ts`：先显示缓存里的那份（没有时是「载入中」），新的回来后就地换掉；
 * 未提交的改动每次展开、版本变、刷新都重取，提交里的文件命中就不再取。`identity` 为 `null` 时不取。不轮询。
 */
function useCachedFetch<T>(
  caches: DiffCaches | null,
  pick: (caches: DiffCaches) => VersionedCache<T>,
  identity: string | null,
  commit: string | null,
  version: string,
  fetch: (signal: AbortSignal) => Promise<T>,
): Polled<T> {
  const cache = caches === null ? undefined : pick(caches);
  const plan = cachePlan({
    identity,
    commit,
    version,
    generation: caches?.generation ?? 0,
    cached: identity === null ? undefined : cache?.peek(identity),
  });
  const polled = usePolled(
    plan.requestKey,
    (signal) =>
      fetch(signal).then((data) => {
        if (identity !== null) cache?.set(identity, version, data);
        return data;
      }),
    { poll: false, missingIsUnavailable: false },
  );
  // 新的还没回来（载入中）时显示缓存里的那份，不缩成占位、不跳；出错照常显示错误。
  if (polled.load.kind === "loading" && plan.stale !== undefined) {
    return { load: { kind: "ready", data: plan.stale, stale: null }, refresh: polled.refresh };
  }
  return polled;
}

/**
 * 一个文件的 diff。`version` 是这一行在列表里的状态与增删数：详情轮询回来数字变了，键跟着变，diff 自己重取。
 * 整页里取回的记在页面缓存里，规则见 `useCachedFetch`。
 */
export function useFileDiff(address: string, request: DiffRequest | null, version: string): Polled<FileDiff> {
  const source = useChangesSource();
  const caches = useContext(DiffCacheContext);
  const identity = request === null ? null : JSON.stringify([address, request.path, request.orig, request.commit, request.staged]);
  return useCachedFetch(caches, (c) => c.diffs, identity, request?.commit ?? null, version, (signal) =>
    source.diff(address, request ?? { path: "", orig: null, commit: null, staged: false }, signal),
  );
}

/** 图片文件某一侧的字节；`request` 为 `null`（区块收起、这一侧不存在）时不取。规则同 `useFileDiff`。 */
export function useImageSide(address: string, request: (DiffRequest & { side: "old" | "new" }) | null, version: string): Polled<ImageBlob> {
  const source = useChangesSource();
  const caches = useContext(DiffCacheContext);
  const identity = request === null ? null : JSON.stringify([address, request.path, request.orig, request.commit, request.staged, request.side]);
  return useCachedFetch(caches, (c) => c.images, identity, request?.commit ?? null, version, (signal) =>
    source.image(address, request ?? { path: "", orig: null, commit: null, staged: false, side: "new" }, signal),
  );
}
