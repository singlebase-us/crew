// app.toml 的视图与写入（PLAN §4.36.5）：外壳把 TOML 解析成普通 JSON 交给页面（`get_app_config`），
// 页面按叶子键发 `set` / `remove`（`set_app_config`），外壳在刚读出的文本上逐键改、保留注释。
// 页面不解析 TOML、不写文件：`prefs/appToml.ts` 只认外壳给的 JSON 形状。

import { inShell, invoke, listen } from "./ipc.ts";

/** 一次叶子键的写入；`path` 是 `doc` 里的键路径，例如 `["terminal", "font_size"]`。 */
export type Op =
  | { op: "set"; path: string[]; value: unknown }
  | { op: "remove"; path: string[] };

/** 文件读不出（语法错、非 UTF-8、超过 256 KiB、没权限）时的行列与英文说明；行列读不出时为 `null`。 */
export interface AppConfigError {
  line: number | null;
  column: number | null;
  message: string;
}

/** `get_app_config` 的回复，也是 `set_app_config` 的回复（§4.36.5）。 */
export interface AppConfigView {
  /** app.toml 的绝对路径（设置页显示，可复制）。 */
  path: string;
  /** 从 1 起，每次内容变化 +1；页面按它丢弃过时的视图。 */
  revision: number;
  /** 文件在不在；不存在时 `doc` 是 `{}`。 */
  exists: boolean;
  /** 文件内容转成的 JSON；读不出时为 `null`。 */
  doc: Record<string, unknown> | null;
  error: AppConfigError | null;
}

/** 不在外壳里（浏览器、单测）时的视图：全按默认值，等于一个不存在的 app.toml。 */
export const EMPTY_VIEW: AppConfigView = { path: "", revision: 0, exists: false, doc: {}, error: null };

/**
 * 读取失败时的视图：`doc` 为 `null`、`error` 不为 `null`（§4.36.8）。
 * 不能退成 `EMPTY_VIEW`——那等于「文件不存在、内容为空」，迁移会以为文件里什么都没有，把旧设置写进去。
 */
function unreadable(message: string): AppConfigView {
  return { path: "", revision: 0, exists: false, doc: null, error: { line: null, column: null, message } };
}

/** 校验 `get_app_config` 的回复；形状不对返回 `null`（调用方当作 `EMPTY_VIEW`）。 */
export function parseAppConfig(value: unknown): AppConfigView | null {
  if (typeof value !== "object" || value === null) return null;
  const v = value as Record<string, unknown>;
  if (typeof v.path !== "string" || typeof v.exists !== "boolean") return null;
  if (typeof v.revision !== "number" || !Number.isInteger(v.revision) || v.revision < 0) return null;
  const doc = v.doc === null ? null : asDoc(v.doc);
  if (doc === undefined) return null;
  const error = v.error === null || v.error === undefined ? null : parseError(v.error);
  if (error === undefined) return null;
  return { path: v.path, revision: v.revision, exists: v.exists, doc, error };
}

/** `doc` 只认普通对象；数组与标量不是合法的文件内容。 */
function asDoc(value: unknown): Record<string, unknown> | null | undefined {
  if (value === null) return null;
  if (value === undefined) return undefined;
  if (typeof value !== "object" || Array.isArray(value)) return undefined;
  return value as Record<string, unknown>;
}

function parseError(value: unknown): AppConfigError | null | undefined {
  if (typeof value !== "object") return undefined;
  const v = value as Record<string, unknown>;
  if (typeof v.message !== "string") return undefined;
  const line = v.line === null || v.line === undefined ? null : v.line;
  const column = v.column === null || v.column === undefined ? null : v.column;
  if (line !== null && typeof line !== "number") return undefined;
  if (column !== null && typeof column !== "number") return undefined;
  return { line, column, message: v.message };
}

/** 启动时读一次（§4.36.5 的启动顺序）。读不出来时给一个 `error` 不为 `null` 的视图（见 `unreadable`）。 */
export async function getAppConfig(): Promise<AppConfigView> {
  if (!inShell()) return unreadable("the page is not running inside the crew app");
  try {
    const view = parseAppConfig(await invoke("get_app_config"));
    return view ?? unreadable("the crew app sent a reply this page does not understand");
  } catch (err: unknown) {
    console.warn("crew: get_app_config failed", err);
    const message = err instanceof Error ? err.message : String(err);
    return unreadable(`the app.toml could not be read: ${message}`);
  }
}

/** 发一批叶子键改动，返回写入后的视图；外壳拒绝时 reject 一个 `Problem`（`desktop.ts` 的同形说明）。 */
export async function setAppConfig(ops: readonly Op[]): Promise<AppConfigView> {
  const view = parseAppConfig(await invoke("set_app_config", { ops }));
  if (view === null) throw new Error("the crew app returned a malformed reply to set_app_config");
  return view;
}

/** 外壳说文件变了（`app-config-changed`，不带内容：收到后再问 `get_app_config`）。 */
export function onAppConfigChanged(handler: () => void): () => void {
  return listen("app-config-changed", handler);
}
