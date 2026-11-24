// `/api/*` 的唯一入口：带 token/写请求头、解析 `{error, hint}`、把 ETag 交回调用方。
//
// 安全约定（PLAN §4.6、guard）：token 走 HttpOnly cookie（首次用 `?token=` 访问后由 serve 下发），
// 页面不自己存 token；写请求一律带 `X-Crew-Request: 1`，改文件还要带 `If-Match`（新建交接用
// `"absent"`）。

/** serve 的错误体：`{error, hint}`，冲突（409）另有 `conflict: true`。 */
interface ErrorBody {
  error?: string;
  hint?: string;
  conflict?: boolean;
}

/** 服务端返回了非 2xx：`message` 是 `error`，`hint` 是 `提示：…` 的后半句。 */
export class HttpError extends Error {
  readonly status: number;
  readonly hint: string;
  /** 409：文件在别处改过，页面要提示重新载入。 */
  readonly conflict: boolean;

  constructor(status: number, message: string, hint: string, conflict = false) {
    super(message);
    this.name = "HttpError";
    this.status = status;
    this.hint = hint;
    this.conflict = conflict;
  }
}

/** 连不上 serve（它被关掉了、或者页面是离线打开的）。 */
export class NetworkError extends Error {
  constructor(cause: unknown) {
    super(cause instanceof Error ? cause.message : String(cause));
    this.name = "NetworkError";
  }
}

/** 一个响应：`data` 是解析后的 JSON，`etag` 来自 `ETag` 头（没有就是 `null`）。 */
export interface Reply<T> {
  data: T;
  etag: string | null;
}

/** 界面上要显示的「出了什么问题 + 下一步」，和 CLI 的 `提示：` 对齐。 */
export function explain(err: unknown): { message: string; hint: string } {
  if (err instanceof HttpError) return { message: err.message, hint: err.hint };
  if (err instanceof NetworkError) {
    return {
      message: "连不上 crew serve",
      hint: "确认 crew serve 还在运行（终端里看它的输出），然后刷新页面",
    };
  }
  return { message: err instanceof Error ? err.message : String(err), hint: "" };
}

interface RequestOptions {
  method?: "GET" | "POST" | "PUT" | "DELETE";
  /** 请求体，会被 JSON 序列化；GET/DELETE 也可以带（归档要 `{confirm}`）。 */
  body?: unknown;
  /** `If-Match`：改文件的版本；新建交接传 `"absent"`。 */
  ifMatch?: string;
  signal?: AbortSignal;
}

export async function request<T>(path: string, options: RequestOptions = {}): Promise<Reply<T>> {
  const method = options.method ?? "GET";
  const headers: Record<string, string> = { "X-Crew-Request": "1" };
  if (options.ifMatch !== undefined) headers["If-Match"] = options.ifMatch;
  // 写请求一律带上 JSON 请求体（没参数就 `{}`）：serve 的写入校验按 Content-Type 判断
  // 请求体是不是 JSON，无体的 DELETE 会被判成 415。旧网页也是这样发的。
  let body: string | undefined;
  if (method !== "GET") {
    headers["Content-Type"] = "application/json";
    body = JSON.stringify(options.body ?? {});
  }

  const init: RequestInit = { method, headers, credentials: "same-origin" };
  if (body !== undefined) init.body = body;
  if (options.signal !== undefined) init.signal = options.signal;

  let response: Response;
  try {
    response = await fetch(path, init);
  } catch (cause) {
    throw new NetworkError(cause);
  }

  if (!response.ok) {
    throw await toHttpError(response);
  }
  const etag = response.headers.get("ETag");
  const text = await response.text();
  // 2xx 也要防一手：serve 被中间层（代理、容器健康页）换掉时会返回 HTML，直接抛 SyntaxError
  // 的话界面上只有一句无法解释的 `Unexpected token '<'`。
  let data: T;
  try {
    data = (text === "" ? null : JSON.parse(text)) as T;
  } catch {
    throw new HttpError(
      response.status,
      `服务端返回的不是 JSON（HTTP ${response.status}）`,
      "刷新页面重试；如果反复出现，看 crew serve 的终端输出有没有报错",
    );
  }
  return { data, etag };
}

async function toHttpError(response: Response): Promise<HttpError> {
  let message = `${response.status} ${response.statusText}`;
  let hint = "";
  let conflict = false;
  try {
    const text = await response.text();
    if (text) {
      const body = JSON.parse(text) as ErrorBody;
      message = body.error ?? message;
      hint = body.hint ?? "";
      conflict = body.conflict === true;
    }
  } catch {
    // 不是 JSON（例如反向代理的 HTML 错误页）：保留状态码说法。
  }
  if (!hint && (response.status === 401 || response.status === 403)) {
    hint = "token 不对或过期：重新打开 crew serve 打印的地址（带 ?token=）再试";
  }
  return new HttpError(response.status, message, hint, conflict);
}
