// 几个共用的小 hook：请求状态、hash 路由、轮询。不引状态库（PLAN §4.14）。

import { useCallback, useEffect, useRef, useState } from "react";
import { explain, type Reply } from "./api/client";

/** 一次请求的状态。`error` 是给人看的「出了什么问题（提示：下一步）」。 */
export interface Async<T> {
  data: T | null;
  /** GET 回来的 `ETag`，写操作时当 `If-Match`。 */
  etag: string | null;
  error: string | null;
  loading: boolean;
  reload: () => void;
  /** 写操作成功后把新数据塞回去，不重新请求。 */
  set: (next: { data: T; etag?: string | null }) => void;
}

/**
 * 跑一个 GET 请求。`key` 变了就重新请求（员工名、标签页这类参数放进去）；
 * `load` 传 `null` 表示这次不请求（例如还没选中员工）。
 */
export function useAsync<T>(
  load: (() => Promise<Reply<T>>) | null,
  key: string,
): Async<T> {
  const [state, setState] = useState<{
    data: T | null;
    etag: string | null;
    error: string | null;
    loading: boolean;
  }>({ data: null, etag: null, error: null, loading: load !== null });
  const [nonce, setNonce] = useState(0);
  const loadRef = useRef(load);
  loadRef.current = load;

  useEffect(() => {
    const fn = loadRef.current;
    if (!fn) {
      setState({ data: null, etag: null, error: null, loading: false });
      return;
    }
    let alive = true;
    setState((prev) => ({ ...prev, loading: true, error: null }));
    fn().then(
      (reply) => {
        if (alive) setState({ data: reply.data, etag: reply.etag, error: null, loading: false });
      },
      (err: unknown) => {
        if (!alive) return;
        const { message, hint } = explain(err);
        setState({
          data: null,
          etag: null,
          error: hint ? `${message}（提示：${hint}）` : message,
          loading: false,
        });
      },
    );
    return () => {
      alive = false;
    };
  }, [key, nonce]);

  const reload = useCallback(() => setNonce((n) => n + 1), []);
  const set = useCallback((next: { data: T; etag?: string | null }) => {
    setState((prev) => ({ ...prev, data: next.data, etag: next.etag ?? prev.etag }));
  }, []);

  return { ...state, reload, set };
}

/** 每 `ms` 毫秒调一次 `fn`（第一次立即调）。`ms` 为 0 或负数时不启动。 */
export function useInterval(fn: () => void, ms: number): void {
  const fnRef = useRef(fn);
  fnRef.current = fn;
  useEffect(() => {
    if (ms <= 0) return;
    const id = window.setInterval(() => fnRef.current(), ms);
    return () => window.clearInterval(id);
  }, [ms]);
}

/** 主区域显示什么。放在 hash 里，刷新和后退都还成立（PLAN §4.14）。 */
export type Route = { kind: "staff"; name: string } | { kind: "skills" } | { kind: "empty" };

export function parseHash(hash: string): Route {
  const raw = hash.replace(/^#\/?/, "");
  if (raw === "skills") return { kind: "skills" };
  const staff = /^staff\/(.+)$/.exec(raw);
  if (staff?.[1]) return { kind: "staff", name: decodeURIComponent(staff[1]) };
  return { kind: "empty" };
}

export function routeHash(route: Route): string {
  switch (route.kind) {
    case "staff":
      return `#staff/${encodeURIComponent(route.name)}`;
    case "skills":
      return "#skills";
    case "empty":
      return "#";
  }
}

export function useRoute(): [Route, (route: Route) => void] {
  const [route, setRoute] = useState<Route>(() => parseHash(window.location.hash));

  useEffect(() => {
    const onChange = () => setRoute(parseHash(window.location.hash));
    window.addEventListener("hashchange", onChange);
    return () => window.removeEventListener("hashchange", onChange);
  }, []);

  const go = useCallback((next: Route) => {
    const hash = routeHash(next);
    if (window.location.hash !== hash) window.location.hash = hash;
    else setRoute(next);
  }, []);

  return [route, go];
}
