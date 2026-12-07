// 页面与桌面外壳之间的唯一入口（PLAN §4.31.1）：全应用只有这里碰 `window.__TAURI__`
// （`web/src/arch.test.ts` 检查）。
//
// 不引 `@tauri-apps/api`：`tauri.conf.json` 的 `withGlobalTauri` 已经把 `invoke`、`Channel`、`listen`
// 放在全局，为一层薄封装加一个 npm 依赖不划算（AGENTS.md「依赖」，选择页 `desktop/ui/src/tauri.ts` 同理）。
// 外壳里的形状由 `tauri()` 在运行时核对；不在外壳里（单测、node）时它是 `null`。

import { asWireReply, type Send } from "./wire.ts";

/** `Channel` 的最小形状：外壳往里发消息，`onmessage` 收。 */
export interface IpcChannel<T> {
  onmessage: (message: T) => void;
}

interface TauriGlobal {
  core: {
    invoke(command: string, args?: Record<string, unknown>): Promise<unknown>;
    Channel: new <T>() => IpcChannel<T>;
  };
  event: {
    listen(event: string, handler: (event: unknown) => void): Promise<() => void>;
  };
}

/**
 * 开发构建（`vite dev`）里 mock 模式装的假外壳（`web/dev/mock/install.ts`）。`__CREW_DEV__` 由 vite 的
 * `define` 给：dev server 里是 `true`，正式构建是 `false`，这段连同 mock 的名字一起被裁掉
 * （`web/bundle.test.ts` 检查）；node 的单测里没有定义，按 `false`。
 */
function devMock(): unknown {
  if (typeof __CREW_DEV__ === "undefined" || !__CREW_DEV__) return undefined;
  return (globalThis as { __CREW_MOCK_TAURI__?: unknown }).__CREW_MOCK_TAURI__;
}

/** `window.__TAURI__`，形状对才给；窗口按钮另取 `window` 那一块（`tauriWindowGlobal`）。 */
function tauri(): TauriGlobal | null {
  const value = devMock() ?? (globalThis as { __TAURI__?: unknown }).__TAURI__;
  if (typeof value !== "object" || value === null) return null;
  const { core, event } = value as Partial<TauriGlobal>;
  if (typeof core?.invoke !== "function" || typeof core.Channel !== "function") return null;
  if (typeof event?.listen !== "function") return null;
  return value as TauriGlobal;
}

/** 在桌面外壳里（有 IPC）。 */
export function inShell(): boolean {
  return tauri() !== null;
}

/** 窗口按钮要的原始全局（`shell/windowButtons.ts` 自己核对形状）。 */
export function tauriWindowGlobal(): unknown {
  return (globalThis as { __TAURI__?: unknown }).__TAURI__;
}

class NoShell extends Error {
  constructor() {
    super("the page is not running inside the crew app");
    this.name = "NoShell";
  }
}

export function invoke(command: string, args?: Record<string, unknown>): Promise<unknown> {
  const t = tauri();
  if (t === null) return Promise.reject(new NoShell());
  return t.core.invoke(command, args);
}

export function channel<T>(onmessage: (message: T) => void): IpcChannel<T> {
  const t = tauri();
  if (t === null) throw new NoShell();
  const ch = new t.core.Channel<T>();
  ch.onmessage = onmessage;
  return ch;
}

/**
 * 订阅外壳发给本窗口的事件；返回退订函数。不在外壳里时什么都不做。`handler` 收到事件的 `payload`
 * （外壳原样给的，调用方自己核对形状）；`onReady` 在订阅真正生效时调一次：那之前发出的事件收不到，
 * 调用方借它补一次（PLAN §4.35.7）。
 */
export function listen(event: string, handler: (payload: unknown) => void, onReady?: () => void): () => void {
  const t = tauri();
  if (t === null) return () => {};
  let off: (() => void) | null = null;
  let cancelled = false;
  t.event.listen(event, (raw) => handler(eventPayload(raw))).then(
    (unlisten) => {
      if (cancelled) {
        unlisten();
        return;
      }
      off = unlisten;
      onReady?.();
    },
    (err: unknown) => console.warn(`crew: cannot listen to ${event}`, err),
  );
  return () => {
    cancelled = true;
    off?.();
  };
}

/** Tauri 事件对象 `{ event, id, payload }` 里的 `payload`；形状不对是 `undefined`。 */
function eventPayload(raw: unknown): unknown {
  return typeof raw === "object" && raw !== null ? (raw as { payload?: unknown }).payload : undefined;
}

/**
 * 整页缩放（设置页「界面缩放」）：WebView 自己的缩放（`webview.setZoom`），文字按新的设备像素重新排、
 * 不糊，终端跟着一起缩放。没有外壳时返回 `false`，由调用方退回 CSS（开发时的浏览器 mock）。
 */
export async function setPageZoom(scale: number): Promise<boolean> {
  const value = (globalThis as { __TAURI__?: unknown }).__TAURI__ as
    | { webview?: { getCurrentWebview?: () => { setZoom?: (s: number) => Promise<void> } } }
    | undefined;
  const webview = value?.webview?.getCurrentWebview?.();
  if (typeof webview?.setZoom !== "function") return false;
  await webview.setZoom(scale);
  return true;
}

/** `/api/*` 经外壳转给 serve（§4.31.1 `api`）。回复形状不对当作送不到。 */
export const ipcSend: Send = async (wire) => {
  const raw = await invoke("api", { ...wire });
  const reply = asWireReply(raw);
  if (reply === null) throw new Error("the crew app returned a malformed reply to an api call");
  return reply;
};
