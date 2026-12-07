// 后台静默重取的纯逻辑（`useAsync().refresh`，PLAN §4.35.7）：serve 推来「员工变了」的事件后，
// 页面不重开也跟上，但不进加载态、数据没变就不换引用（不触发重渲染）、失败留旧数据。

/** 两份 JSON 数据是否相同（接口回来的数据只有对象、数组、字符串、数字、布尔、null）。 */
export function sameJson(a: unknown, b: unknown): boolean {
  if (a === b) return true;
  if (a === null || b === null || typeof a !== "object" || typeof b !== "object") return false;
  if (Array.isArray(a) !== Array.isArray(b)) return false;
  if (Array.isArray(a) && Array.isArray(b)) {
    return a.length === b.length && a.every((item, index) => sameJson(item, b[index]));
  }
  const left = a as Record<string, unknown>;
  const right = b as Record<string, unknown>;
  const keys = Object.keys(left);
  if (keys.length !== Object.keys(right).length) return false;
  return keys.every((key) => Object.hasOwn(right, key) && sameJson(left[key], right[key]));
}

/** `useAsync` 一个 key 的状态里，静默刷新关心的部分。 */
export interface QuietSlot<T> {
  key: string;
  data: T | null;
  etag: string | null;
  error: unknown;
  loading: boolean;
}

/**
 * 静默刷新成功回来后的新状态。什么都没变时原样返回 `prev`（React 据此跳过重渲染）；
 * 只有 etag 变了时保留旧的 data 引用。不属于这个 key、或正在正常加载时也返回 `prev`：
 * 那次加载的结果为准。
 */
export function quietMerge<T, S extends QuietSlot<T>>(prev: S, key: string, data: T, etag: string | null): S {
  if (prev.key !== key || prev.loading) return prev;
  const same = sameJson(prev.data, data);
  if (same && prev.etag === etag && prev.error === null) return prev;
  return { ...prev, data: same ? prev.data : data, etag, error: null };
}

/** 一个 `useAsync` 的请求是否在途，以及在途期间是否又有人要过一次。 */
export interface Flight {
  busy: boolean;
  again: boolean;
}

export const IDLE: Flight = { busy: false, again: false };

/**
 * 要一次重取。空闲就发（`start`）；在途就记一笔、回来再补：在途的请求可能是变化之前发出的，
 * 直接跳过会丢掉这次变化（事件不会再来第二遍）。要多少次都只记一笔。
 */
export function askFlight(flight: Flight): { next: Flight; start: boolean } {
  if (flight.busy) return { next: { busy: true, again: true }, start: false };
  return { next: { busy: true, again: false }, start: true };
}

/** 在途的请求结束了（成功、失败都算）。在途期间有人要过，就再发一次。 */
export function settleFlight(flight: Flight): { next: Flight; start: boolean } {
  if (flight.again) return { next: { busy: true, again: false }, start: true };
  return { next: IDLE, start: false };
}
