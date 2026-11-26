// `/api/*` 的唯一入口：带 token/写请求头、解析 `{error, hint}`、把 ETag 交回调用方。
//
// 安全约定（PLAN §4.6、guard）：token 走 HttpOnly cookie（首次用 `?token=` 访问后由 serve 下发），
// 页面不自己存 token；写请求一律带 `X-Crew-Request: 1`，改文件还要带 `If-Match`（新建交接用
// `"absent"`）。

import { SOURCE_LANG } from "../i18n/core.ts";
import type { Lang, Msg, Params } from "../i18n/core.ts";
import { translate } from "../i18n/messages.ts";
import type { SimilarCandidate } from "./types.ts";

/**
 * 把英文原句变成界面文案：`useT()` 就是这个形状。不传时用源语言（英文），给没有界面
 * 上下文的调用方（这个文件里的 `request`）。
 */
export type Translate = (msg: Msg, params?: Params) => string;

const sourceText: Translate = (msg, params) => translate(SOURCE_LANG, msg, params);

/**
 * serve 的错误体：`{error, hint}`。409 有两种：版本冲突带 `conflict: true`，新增记忆与已有
 * 条目相似带 `similar`（PLAN §4.19 MI2）。
 */
interface ErrorBody {
  error?: string;
  hint?: string;
  conflict?: boolean;
  similar?: unknown;
}

/**
 * 取出 409 里的相似候选；形状不对（不是数组、缺字段）一律当没有，免得页面拿到半截数据，
 * 那样仍按普通错误显示服务端的 `error` / `hint`。
 */
export function parseSimilar(value: unknown): SimilarCandidate[] | null {
  if (!Array.isArray(value) || value.length === 0) return null;
  const out: SimilarCandidate[] = [];
  for (const item of value as unknown[]) {
    if (typeof item !== "object" || item === null) return null;
    const { id, title, score } = item as Record<string, unknown>;
    if (typeof id !== "string" || typeof score !== "number") return null;
    if (title !== null && typeof title !== "string") return null;
    out.push({ id, title, score });
  }
  return out;
}

/**
 * 客户端自己补的文案（不是 JSON、token 过期）：请求发出时还不知道界面语言，所以这里存英文原句，
 * 由 `explain` 按当前语言渲染；`HttpError` 的 `message` / `hint` 同时保留源语言的渲染结果，
 * 给直接读字段的调用方。
 */
interface LocalProblem {
  readonly key: Msg;
  readonly params?: Params;
}

/** 服务端返回了非 2xx：`message` 取 `error`，`hint` 取 `hint`（CLI 里显示成 `hint: …` 那一行）。 */
export class HttpError extends Error {
  readonly status: number;
  readonly hint: string;
  /** 409：文件在别处改过，页面要提示重新载入。 */
  readonly conflict: boolean;
  /** 409：新增的记忆与已有条目相似时的候选（服务端按分数从高到低排）；其余错误为 `null`。 */
  readonly similar: SimilarCandidate[] | null;
  /** 本地的 `message` / `hint` 对应的英文原句；服务端给的文案没有它。 */
  readonly messageProblem: LocalProblem | null;
  readonly hintProblem: LocalProblem | null;

  constructor(
    status: number,
    message: string,
    hint: string,
    conflict = false,
    problems: { message?: LocalProblem; hint?: LocalProblem } = {},
    similar: SimilarCandidate[] | null = null,
  ) {
    super(message);
    this.name = "HttpError";
    this.status = status;
    this.hint = hint;
    this.conflict = conflict;
    this.similar = similar;
    this.messageProblem = problems.message ?? null;
    this.hintProblem = problems.hint ?? null;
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

/**
 * 界面上要显示的「出了什么问题 + 下一步」，和 CLI 的 `hint:` 对齐。
 *
 * `hintLang` 是 hint 这段文字本身的语言，渲染时写在 `<span lang>` 上：客户端自己补的提示
 * （连接失败、token 过期、非 JSON）按当前界面语言渲染，服务端给的 `hint` 一律是英文原样
 * 显示。不区分来源就一律标 `en`，中文界面下会把中文提示念成英文（review-w A1）。
 */
export interface Explained {
  readonly message: string;
  readonly hint: string;
  readonly hintLang: Lang;
}

export function explain(
  err: unknown,
  t: Translate = sourceText,
  lang: Lang = SOURCE_LANG,
): Explained {
  if (err instanceof HttpError) {
    const problem = (local: LocalProblem | null, text: string) =>
      local === null ? text : t(local.key, local.params);
    return {
      message: problem(err.messageProblem, err.message),
      hint: problem(err.hintProblem, err.hint),
      hintLang: err.hintProblem === null ? "en" : lang,
    };
  }
  if (err instanceof NetworkError) {
    return {
      message: t("cannot connect to crew serve"),
      hint: t("check in the terminal that crew serve is still running, then reload the page"),
      hintLang: lang,
    };
  }
  // 既不是 HttpError 也不是 NetworkError：多半是 JS 运行时错误，文案是英文。
  return { message: err instanceof Error ? err.message : String(err), hint: "", hintLang: "en" };
}

/**
 * 界面要留到渲染时再展开的提示，两种形状：
 *
 * - `{ err }`：出错的原始对象（HttpError / NetworkError / 别的），渲染时再交给 `explain`；
 * - `{ key }`：界面自己的校验提示（如「先写点东西」），参数留给渲染时的 `t`。
 *
 * 不存渲染好的字符串，切语言后已经显示的错误也会跟着变（review-w A3）。
 */
export type Deferred =
  | { readonly err: unknown }
  | { readonly key: Msg; readonly params?: Params };

/** 把 `Deferred` 按当前语言展开成 `Explained`。 */
export function resolve(n: Deferred, t: Translate, lang: Lang): Explained {
  if ("err" in n) return explain(n.err, t, lang);
  return { message: t(n.key, n.params), hint: "", hintLang: lang };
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
      sourceText("the server did not return JSON (HTTP {status})", { status: response.status }),
      sourceText("reload the page and try again; if it keeps happening, check the crew serve terminal output for errors"),
      false,
      {
        message: { key: "the server did not return JSON (HTTP {status})", params: { status: response.status } },
        hint: { key: "reload the page and try again; if it keeps happening, check the crew serve terminal output for errors" },
      },
    );
  }
  return { data, etag };
}

async function toHttpError(response: Response): Promise<HttpError> {
  let message = `${response.status} ${response.statusText}`;
  let hint = "";
  let conflict = false;
  let similar: SimilarCandidate[] | null = null;
  try {
    const text = await response.text();
    if (text) {
      const body = JSON.parse(text) as ErrorBody;
      message = body.error ?? message;
      hint = body.hint ?? "";
      conflict = body.conflict === true;
      similar = parseSimilar(body.similar);
    }
  } catch {
    // 不是 JSON（例如反向代理的 HTML 错误页）：保留状态码说法。
  }
  // 401/403 还没给 hint：多半是 token 不对或过期，补一条下一步怎么做。
  const problems: { hint?: LocalProblem } = {};
  if (!hint && (response.status === 401 || response.status === 403)) {
    hint = sourceText("the token is wrong or expired: reopen the address crew serve printed (with ?token=) and try again");
    problems.hint = { key: "the token is wrong or expired: reopen the address crew serve printed (with ?token=) and try again" };
  }
  return new HttpError(response.status, message, hint, conflict, problems, similar);
}
