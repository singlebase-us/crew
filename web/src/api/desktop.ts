// 外壳的 `get_desktop` 与几条外壳命令（PLAN §4.31.1）：取代原来初始化脚本注入的
// `window.__CREW_DESKTOP__` 和「导航到保留路径」。启动时读一次（`loadDesktop`），之后同步取用。

import { inShell, invoke, listen } from "./ipc.ts";

/** 与 `desktop/src/launch.rs` 的 `Location` 同形（serde tag = "kind"）。 */
export type RunLocation = { kind: "native" } | { kind: "wsl"; distro: string };

export interface DesktopInfo {
  location: RunLocation;
  /** `"custom"`：窗口没有系统边框，标题栏与按钮由页面画（§4.12「窗口控制」）。 */
  frame: string;
  /** 当前 serve 的 `api` 号与构建（外壳已经核对过相等，这里只用于显示）；serve 还没连上时为 `null`。 */
  api: number | null;
  build: { version: string; commit: string } | null;
  /** 旧版存在 `127.0.0.1` 下的 `crew-*` cookie 原文，迁移偏好用（`i18n/prefs.ts`）；读不到为 `null`。 */
  legacyCookie: string | null;
  appVersion?: string;
  appUpdatable?: boolean;
}

/** 校验 `get_desktop` 的回复；形状不对返回 `null`（当作不在桌面 app 里）。 */
export function parseDesktop(value: unknown): DesktopInfo | null {
  if (typeof value !== "object" || value === null) return null;
  const v = value as Record<string, unknown>;
  const location = parseLocation(v.location);
  if (location === null || typeof v.frame !== "string") return null;
  const build = typeof v.build === "object" && v.build !== null ? (v.build as Record<string, unknown>) : null;
  return {
    location,
    frame: v.frame,
    api: typeof v.api === "number" ? v.api : null,
    build:
      build === null
        ? null
        : {
            version: typeof build.version === "string" ? build.version : "",
            commit: typeof build.commit === "string" ? build.commit : "",
          },
    ...(typeof v.appVersion === "string" ? { appVersion: v.appVersion } : {}),
    ...(typeof v.appUpdatable === "boolean" ? { appUpdatable: v.appUpdatable } : {}),
    legacyCookie: typeof v.legacyCookie === "string" ? v.legacyCookie : null,
  };
}

/** 外壳没连上 serve 时的说明（`launch::Problem`，英文，外壳写的）。 */
export interface ShellProblem {
  message: string;
  hint: string;
  stderr: string[];
  apiMismatch?: { appApi: number; serveApi: number; serveVersion: string | null };
}

/**
 * 与 serve 的连接走到哪了（外壳 `get_backend`，`page::Backend`）：窗口先开、页面先画骨架，
 * 连上了才画数据（PLAN §4.12「启动」）。`restart`：serve 中途退出、外壳正在重启它（W5）。
 */
export type BackendState =
  | { phase: "connecting"; location: RunLocation | null; restart: boolean }
  | { phase: "ready"; location: RunLocation | null }
  | { phase: "failed"; location: RunLocation | null; problem: ShellProblem };

/** 校验 `get_backend` 的回复；形状不对返回 `null`。 */
export function parseBackend(value: unknown): BackendState | null {
  if (typeof value !== "object" || value === null) return null;
  const v = value as Record<string, unknown>;
  const location = v.location === null || v.location === undefined ? null : parseLocation(v.location);
  switch (v.phase) {
    case "connecting":
      return { phase: "connecting", location, restart: v.restart === true };
    case "ready":
      return { phase: "ready", location };
    case "failed": {
      const p = typeof v.problem === "object" && v.problem !== null ? (v.problem as Record<string, unknown>) : {};
      if (typeof p.message !== "string") return null;
      const mismatch = typeof p.apiMismatch === "object" && p.apiMismatch !== null ? p.apiMismatch as Record<string, unknown> : null;
      const apiMismatch = mismatch !== null && typeof mismatch.appApi === "number" && typeof mismatch.serveApi === "number" && (typeof mismatch.serveVersion === "string" || mismatch.serveVersion === null) ? { appApi: mismatch.appApi, serveApi: mismatch.serveApi, serveVersion: mismatch.serveVersion } : undefined;
      return {
        phase: "failed",
        location,
        problem: {
          ...(apiMismatch === undefined ? {} : { apiMismatch }),
          message: p.message,
          hint: typeof p.hint === "string" ? p.hint : "",
          stderr: Array.isArray(p.stderr) ? p.stderr.map(String) : [],
        },
      };
    }
    default:
      return null;
  }
}

/** 外壳现在的连接状态；不在外壳里（单测、浏览器）时当作已连上。回复不对时也当作连上，交给 `/api/*` 自己报错。 */
export async function getBackend(): Promise<BackendState> {
  if (!inShell()) return { phase: "ready", location: null };
  try {
    return parseBackend(await invoke("get_backend")) ?? { phase: "ready", location: null };
  } catch (err: unknown) {
    console.warn("crew: get_backend failed", err);
    return { phase: "ready", location: null };
  }
}

/** 失败页的「重试」：外壳按保存的运行位置重新启动 serve，窗口不变。 */
export function retryStart(): Promise<void> {
  return invoke("retry_start").then(() => undefined);
}

/** 外壳说连接状态变了（`backend-state`，不带内容：收到后再问 `getBackend`）。 */
export function onBackendState(handler: () => void): () => void {
  return listen("backend-state", handler);
}

function parseLocation(value: unknown): RunLocation | null {
  if (typeof value !== "object" || value === null) return null;
  const { kind, distro } = value as Record<string, unknown>;
  if (kind === "native") return { kind: "native" };
  if (kind === "wsl" && typeof distro === "string" && distro !== "") return { kind: "wsl", distro };
  return null;
}

let current: DesktopInfo | null = null;

/** 启动时调一次。不在外壳里、或外壳回复不对时为 `null`。 */
export async function loadDesktop(): Promise<DesktopInfo | null> {
  try {
    current = parseDesktop(await invoke("get_desktop"));
  } catch {
    current = null;
  }
  return current;
}

/** `loadDesktop` 读到的数据；不在桌面 app 里为 `null`。 */
export function desktop(): DesktopInfo | null {
  return current;
}

/** 结束 serve、回到选择页（外壳关掉本窗口）。 */
export function switchLocation(): Promise<void> {
  return invoke("switch_location").then(() => undefined);
}

/**
 * 第一屏已经提交到 DOM：外壳这时才显示窗口（desktop/src/reveal.rs）。只等 load 事件的话窗口先亮出一块
 * 空的背景色、70–100 ms 后界面才出来（用户 2026-12-03，浅色主题最明显）。失败只记控制台：外壳另有兜底。
 */
export function pageReady(): void {
  // 不看 `current`：`get_desktop` 失败时页面照样画出来了，窗口也该显示。
  if (!inShell()) return;
  invoke("page_ready").catch((err: unknown) => console.warn("crew: page_ready failed", err));
}

/** 页面换了语言：外壳据此改托盘文字（取代读 cookie `crew-lang`）。失败只记控制台。 */
export function setUiLang(lang: string): void {
  if (current === null) return;
  invoke("set_ui_lang", { lang }).catch((err: unknown) => console.warn("crew: set_ui_lang failed", err));
}

/**
 * 页面当前生效的主题：外壳据此设窗口背景，并记下来，下次启动在页面画出来之前就用对颜色（启动不闪，
 * 用户 2026-12-03）。失败只记控制台。
 */
export function setUiTheme(theme: "dark" | "light"): void {
  if (current === null) return;
  invoke("set_ui_theme", { theme }).catch((err: unknown) => console.warn("crew: set_ui_theme failed", err));
}

/** 本机装了的字体族（外壳的 `list_fonts`）；不在外壳里、或外壳列不出来时是空表。 */
export async function listFonts(): Promise<string[]> {
  try {
    const value = await invoke("list_fonts");
    return Array.isArray(value) ? value.filter((v): v is string => typeof v === "string") : [];
  } catch {
    return [];
  }
}

/** serve 重启并通过 hello 校验后外壳发的事件（§4.31.1）。 */
export function onBackendRestarted(handler: () => void): () => void {
  return listen("backend-restarted", handler);
}

/** serve 推来的变更事件（PLAN §4.35.6）。只认识的 `topic` 才有值；以后加的 `topic` 在这里加。 */
export type ServeEvent = { topic: "staff" } | { topic: "hc" } | { topic: "update" };

/**
 * `serve-event` 的载荷：外壳原样转来的 EVENT 帧 payload 文本，`{"topic":"staff"}`、`{"topic":"hc"}`（§4.37.3）。不是字符串、
 * 不是 JSON、没有认识的 `topic` 都是 `null`（页面忽略，PLAN §4.35.6「不认识的 topic 忽略」）。
 */
export function parseServeEvent(payload: unknown): ServeEvent | null {
  if (typeof payload !== "string") return null;
  let value: unknown;
  try {
    value = JSON.parse(payload);
  } catch {
    return null;
  }
  if (typeof value !== "object" || value === null) return null;
  const topic = (value as { topic?: unknown }).topic;
  return topic === "staff" || topic === "hc" || topic === "update" ? { topic } : null;
}

/**
 * 订阅 serve 的变更事件（§4.35.7）；认不出的载荷不交给 `handler`。`onReady`：订阅生效时调一次，
 * 生效之前的变化没有事件，调用方借它补一次重取。不在外壳里时什么都不做。
 */
export function onServeEvent(handler: (event: ServeEvent) => void, onReady: () => void): () => void {
  return listen(
    "serve-event",
    (payload) => {
      const event = parseServeEvent(payload);
      if (event !== null) handler(event);
    },
    onReady,
  );
}
