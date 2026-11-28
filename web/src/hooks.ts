// 几个共用的小 hook：请求状态、hash 路由、轮询。不引状态库（PLAN §4.14）。

import { useCallback, useEffect, useRef, useState } from "react";
import type { Deferred, Reply } from "./api/client";

/** 一次请求的状态。 */
export interface Async<T> {
  data: T | null;
  /** GET 回来的 `ETag`，写操作时当 `If-Match`。 */
  etag: string | null;
  /**
   * 原始错误（`Deferred`），不存拼好的文案：渲染时按**当时**的界面语言展开，
   * 换语言后已经显示的错误也跟着变。展开方式是 `resolve()` / `FailureText`。
   */
  error: Deferred | null;
  loading: boolean;
  reload: () => void;
  /** 写操作成功后把新数据塞回去，不重新请求。只对发起时的 key 生效。 */
  set: (next: { data: T; etag?: string | null }) => void;
}

/** 请求函数。`signal` 在这次请求被取消（切 key、组件卸载）时 abort。 */
export type Loader<T> = (signal: AbortSignal) => Promise<Reply<T>>;

interface Snapshot<T> {
  /** 这份数据属于哪个 key；换 key 后旧数据一律视为不存在。 */
  key: string;
  data: T | null;
  etag: string | null;
  error: Deferred | null;
  loading: boolean;
}

/**
 * 跑一个 GET 请求。`key` 变了就重新请求（员工名、标签页这类参数放进去）；
 * `load` 传 `null` 表示这次不请求（例如还没选中员工）。
 *
 * 换 key 的瞬间就把 data 和 etag 清掉：新响应回来之前，页面不能拿上一个员工的数据
 * 顶替（旧实现只加 `alive` 标记挡晚到的响应，挡不住这段窗口），也不能把旧 ETag
 * 带进下一个员工的写请求。
 *
 * 同一个 key 的重新载入（`reload()`）保留旧 data 和 etag：页面不闪回「加载中…」，
 * 编辑器这类按数据挂载的组件不会重建（焦点、撤销栈都留在原处）。刷新失败时也只
 * 填 `error`、留着旧数据，下一次成功刷新再覆盖。
 */
export function useAsync<T>(load: Loader<T> | null, key: string): Async<T> {
  const [state, setState] = useState<Snapshot<T>>({
    key,
    data: null,
    etag: null,
    error: null,
    loading: load !== null,
  });
  const [nonce, setNonce] = useState(0);
  const loadRef = useRef(load);
  loadRef.current = load;
  // 面板常驻、第一次可见才发请求（`null` → 有 loader）：`started` 变化时 key 不变，
  // 所以把「有没有 loader」也放进依赖，否则那次切换不会触发请求。
  const idle = load === null;

  useEffect(() => {
    const fn = loadRef.current;
    if (!fn) {
      setState({ key, data: null, etag: null, error: null, loading: false });
      return;
    }
    const controller = new AbortController();
    const aborted = (): boolean => controller.signal.aborted;
    const sameKey = (prev: Snapshot<T>): boolean => prev.key === key;
    setState((prev) => ({
      key,
      data: sameKey(prev) ? prev.data : null,
      etag: sameKey(prev) ? prev.etag : null,
      error: null,
      loading: true,
    }));
    fn(controller.signal).then(
      (reply) => {
        if (aborted()) return;
        setState({ key, data: reply.data, etag: reply.etag, error: null, loading: false });
      },
      (err: unknown) => {
        if (aborted()) return;
        setState((prev) => ({
          key,
          data: sameKey(prev) ? prev.data : null,
          etag: sameKey(prev) ? prev.etag : null,
          error: { err },
          loading: false,
        }));
      },
    );
    return () => controller.abort();
  }, [key, nonce, idle]);

  const reload = useCallback(() => setNonce((n) => n + 1), []);
  const set = useCallback(
    (next: { data: T; etag?: string | null }) => {
      // 只写自己这个 key 的槽位：保存回调里拿到的 set 属于发起时的员工，
      // 用户中途切走后迟到的结果不能覆盖新员工的数据。
      setState((prev) =>
        prev.key === key
          ? { ...prev, data: next.data, etag: next.etag ?? prev.etag }
          : prev,
      );
    },
    [key],
  );

  // key 变了但 effect 还没跑完这一帧：不返回上一个 key 的 data / etag。
  if (state.key !== key) {
    return { data: null, etag: null, error: null, loading: load !== null, reload, set };
  }
  return { data: state.data, etag: state.etag, error: state.error, loading: state.loading, reload, set };
}

/** 每 `ms` 毫秒调一次 `fn`。`ms` 为 0 或负数时不启动；要立刻跑一次，调用方自己先调一遍。 */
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
export type Route =
  | { kind: "staff"; name: string }
  | { kind: "flow" }
  // 终端查看（PLAN §4.23）：按终端地址而不是员工名，非 crew 实例也能看。
  | { kind: "term"; address: string }
  // `section`：直接跳到设置页的某一节（终端页顶栏的「终端设置」用 `#settings/terminal`）。
  | { kind: "settings"; section?: "terminal" }
  | { kind: "empty" };

export function parseHash(hash: string): Route {
  const raw = hash.replace(/^#\/?/, "");
  if (raw === "flow") return { kind: "flow" };
  const term = /^term\/(.+)$/.exec(raw);
  if (term?.[1] !== undefined) {
    try {
      const address = decodeURIComponent(term[1]);
      return address === "" ? { kind: "empty" } : { kind: "term", address };
    } catch {
      return { kind: "empty" };
    }
  }
  if (raw === "settings") return { kind: "settings" };
  if (raw === "settings/terminal") return { kind: "settings", section: "terminal" };
  const staff = /^staff\/(.+)$/.exec(raw);
  const name = staff?.[1];
  if (name === undefined) return { kind: "empty" };
  // 手写/外链带来的坏转义（`#staff/%E0`）会让 decodeURIComponent 抛 URIError；
  // 渲染期抛异常会整页白屏，所以当成没有选中员工。
  try {
    return { kind: "staff", name: decodeURIComponent(name) };
  } catch {
    return { kind: "empty" };
  }
}

export function routeHash(route: Route): string {
  switch (route.kind) {
    case "staff":
      return `#staff/${encodeURIComponent(route.name)}`;
    case "flow":
      return "#flow";
    case "term":
      // 地址里可能有 `/`（远端终端 `wsl/t67`），逐段编码，服务端按最后一段切子路径。
      return `#term/${route.address.split("/").map(encodeURIComponent).join("/")}`;
    case "settings":
      if (route.section === "terminal") return "#settings/terminal";
      return "#settings";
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

  // 主区域的切换不产生历史记录：旧网页用 replaceState，j / k 连按不该把后退按钮塞满。
  // replaceState 不触发 hashchange，所以这里必须自己 setRoute。
  const go = useCallback((next: Route) => {
    const hash = routeHash(next);
    if (window.location.hash !== hash) window.history.replaceState(null, "", hash);
    setRoute(next);
  }, []);

  return [route, go];
}
