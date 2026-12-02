// `/api/*` 请求在传输层的形状（PLAN §4.31.1 的 `api` 命令）：页面只认这一层，底下是 Tauri IPC
// （`ipc.ts`）还是 HTTP 由 `client.ts` 选。
//
// 回复是 serve 的原样：非 2xx 也是正常的回复（`{error, hint}` 由 `client.ts` 解析），只有「根本没送到」
// 才是失败（`NetworkError`）。

export type Method = "GET" | "POST" | "PUT" | "DELETE";

export interface WireRequest {
  method: Method;
  /** 以 `/api/` 开头，可带 `?query`。 */
  path: string;
  /** JSON 文本；GET 不带。 */
  body?: string;
  /** 原样作为 `If-Match`。 */
  ifMatch?: string;
}

export interface WireReply {
  status: number;
  /** `ETag`；没有时为 `null`。 */
  etag: string | null;
  contentType: string;
  /** 回复体原文（JSON 或空串）。 */
  body: string;
}

/** 发一个请求。送不到（外壳 / serve 不在）时 reject，`client.ts` 把它包成 `NetworkError`。 */
export type Send = (request: WireRequest) => Promise<WireReply>;

/** 把一个回复对象验成 `WireReply`；外壳给的形状不对时返回 `null`（当作送不到）。 */
export function asWireReply(value: unknown): WireReply | null {
  if (typeof value !== "object" || value === null) return null;
  const { status, etag, contentType, body } = value as Record<string, unknown>;
  if (typeof status !== "number" || !Number.isInteger(status)) return null;
  if (etag !== null && etag !== undefined && typeof etag !== "string") return null;
  if (typeof body !== "string") return null;
  return {
    status,
    etag: typeof etag === "string" ? etag : null,
    contentType: typeof contentType === "string" ? contentType : "",
    body,
  };
}
