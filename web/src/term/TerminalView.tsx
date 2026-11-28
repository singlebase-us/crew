// 终端查看页（PLAN §4.23）：把 `/api/terminals/<addr>/ws` 推来的字节写进 xterm。
//
// 面板多大终端就多大：FitAddon 量出面板能放多少行列，终端本地排成这个尺寸，并把它告诉服务端
// （握手时放在地址里，之后每次变化发一条尺寸消息），hc 那边的终端跟着排版。不做 CSS 缩放，
// 字号不随面板变。
//
// 终端就是用来输入的：连上之后焦点放进终端，`onData` 的字节作为二进制帧发出，服务端转成 hc 的输入。
// 没有「接管 / 释放」这一步（用户 2026-11-28）；Ctrl+\ 不发（见 `input.ts` 的 `DETACH_KEY`）。
//
// 字体、光标、配色来自终端设置（`settings.ts`，设置页里改）；改了立刻套到开着的终端上，重新量行列、
// 发尺寸。`Ctrl+=` / `Ctrl+-` / `Ctrl+0` 和 `Ctrl+滚轮`（macOS 用 Cmd）缩放终端字号：在捕获阶段拦下，
// 不让 WebView 整页缩放，也不发给终端。
//
// 换实例不重建终端，只换连接（见 `drop`），切换时不闪、不跳尺寸、不多开 WebGL 上下文。
//
// 实时画面断掉之后退回到 M0 的快照（`/api/terminals/<addr>/screen`），免得只剩一块空屏。

import { FitAddon } from "@xterm/addon-fit";
import { UnicodeGraphemesAddon } from "@xterm/addon-unicode-graphemes";
import { WebglAddon } from "@xterm/addon-webgl";
import { type ITerminalOptions, Terminal } from "@xterm/xterm";
import { useEffect, useRef, useState } from "react";
import { type Deferred } from "../api/client";
import { api } from "../api/endpoints";
import { useT } from "../i18n/I18nProvider";
import type { Theme } from "../shell/theme";
import { FailureText } from "../widgets/Failure";
import { binaryFrames, inputFrames } from "./input";
import { patchStyleNonce } from "./noncePatch";
import {
  effectiveFontSize,
  type TermSettings,
  wheelZoom,
  xtermCursorStyle,
  zoomAction,
  zoomed,
} from "./settings";
import { clampSize, parseSize, sameSize, type Size, sizeMessage, streamPath } from "./size";
import { resolveTheme, type TermTheme } from "./themes";
import { useTermSettings } from "./useTermSettings";
import { type BatchTimers, RESET, replacing, WriteBatcher } from "./writeBatch";
import "@xterm/xterm/css/xterm.css";

// attach 不带历史（`history: 0`），这里留的是打开页面之后滚出屏幕的内容。
const SCROLLBACK = 5000;
// 拖动面板边框时等它停下来再排版：每发一次尺寸，终端里的程序就要整屏重排一次。
const REFIT_DELAY_MS = 80;

// 新连接一直没有输出时，等这么久就清掉上一个终端的画面。
const STALE_PICTURE_MS = 400;

/**
 * 卸载时主动交还 WebGL 上下文。WebGL 插件 dispose 只摘掉画布，上下文要等垃圾回收；浏览器对同时存在的
 * 上下文数有上限（Chromium 16 个），反复进出终端页会把最早的挤掉。`before` 是加载插件之前已有的画布：
 * 之后多出来的都已经有上下文（WebGL 或插件链接层的 2d），这里 `getContext("webgl2")` 只会拿到
 * 已有的那个，不会新建。
 */
function glReleaser(host: HTMLElement, before: Set<HTMLCanvasElement>): () => void {
  const lose: WEBGL_lose_context[] = [];
  for (const canvas of host.querySelectorAll("canvas")) {
    if (before.has(canvas)) continue;
    const extension = canvas.getContext("webgl2")?.getExtension("WEBGL_lose_context");
    if (extension) lose.push(extension);
  }
  return () => {
    for (const extension of lose) extension.loseContext();
  };
}

/** 一条到某个终端的实时连接。 */
interface Connection {
  address: string;
  socket: WebSocket;
  /** 最近一次告诉服务端的尺寸；一样的不重发。 */
  sent: Size | null;
  batcher: WriteBatcher;
  abort: AbortController;
  /** 还没画过这条连接的内容（屏上可能还是上一个终端的画面）。 */
  fresh: boolean;
  /** 已经换掉或卸载：之后的事件都不理。 */
  done: boolean;
  blank: number | undefined;
}

interface Controller {
  show(address: string): void;
  refit(): void;
}

/** 设置 + 配色 → xterm 的选项。 */
function termOptions(settings: TermSettings, palette: TermTheme): ITerminalOptions {
  return {
    fontFamily: settings.fontFamily,
    fontSize: effectiveFontSize(settings),
    lineHeight: settings.lineHeight,
    letterSpacing: settings.letterSpacing,
    fontWeight: settings.fontWeight,
    fontWeightBold: settings.fontWeightBold,
    cursorStyle: xtermCursorStyle(settings.cursorStyle),
    cursorBlink: settings.cursorBlink,
    theme: palette.colors,
  };
}

/** 焦点在终端以外的可输入控件里（输入框、下拉框、可编辑区域）。 */
function typingElsewhere(host: HTMLElement): boolean {
  const active = document.activeElement;
  if (!(active instanceof HTMLElement) || host.contains(active)) return false;
  return active.isContentEditable || active.matches("input, textarea, select");
}

function isMac(): boolean {
  return /Mac|iPhone|iPad/.test(navigator.platform);
}

const timers: BatchTimers = {
  frame(callback) {
    const id = requestAnimationFrame(callback);
    return () => cancelAnimationFrame(id);
  },
  timeout(callback, ms) {
    const id = window.setTimeout(callback, ms);
    return () => window.clearTimeout(id);
  },
};

function atBottom(terminal: Terminal): boolean {
  const buffer = terminal.buffer.active;
  return buffer.viewportY >= buffer.baseY;
}

export interface TerminalViewProps {
  address: string;
  /** 给人看的名字（title + 实例后缀，DESIGN 第 24 条）；还不知道是谁时为 `null`。地址只进悬浮提示。 */
  label: string | null;
  /** 界面明暗：配色选「跟随界面」时用来挑亮 / 暗终端配色。 */
  uiTheme: Theme;
  onClose: () => void;
  /** 去设置页的「终端」一节。 */
  onSettings: () => void;
  /** 这个终端是某个员工的实例时，打开员工档案；不是时为 `null`（按钮不出现）。 */
  onProfile: (() => void) | null;
}

export function TerminalView({ address, label, uiTheme, onClose, onSettings, onProfile }: TerminalViewProps) {
  const t = useT();
  const hostRef = useRef<HTMLDivElement>(null);
  const terminalRef = useRef<Terminal | null>(null);
  const [settings, updateSettings] = useTermSettings();
  const palette = resolveTheme(settings, uiTheme);
  // 建终端时用的初始选项；之后的变化由下面单独的 effect 套上去，不重建终端、不断开连接。
  const optionsRef = useRef(termOptions(settings, palette));
  optionsRef.current = termOptions(settings, palette);
  // 建终端的 effect 交出来的操作：换实例、换字体后重排。
  const controllerRef = useRef<Controller | null>(null);
  const [state, setState] = useState<"connecting" | "live" | "idle">("connecting");
  const [snapshot, setSnapshot] = useState(false);
  const [failure, setFailure] = useState<Deferred | null>(null);
  // 给验证用的把手（`data-renderer` / `data-cols` / `data-rows`）：WebGL 渲染时 DOM 里没有逐行的元素可数。
  const [renderer, setRenderer] = useState<"webgl" | "dom" | null>(null);
  const [grid, setGrid] = useState<Size | null>(null);

  useEffect(() => {
    const host = hostRef.current;
    if (host === null) return;
    const restore = patchStyleNonce();
    const terminal = new Terminal({
      // `unicode.activeVersion` 是 proposed API，字素簇插件要用。
      allowProposedApi: true,
      convertEol: true,
      cursorBlink: false,
      scrollback: SCROLLBACK,
      ...optionsRef.current,
    });
    const fit = new FitAddon();
    terminal.loadAddon(fit);
    // 按 Unicode 15 的字素簇算宽度（插件加载时自己切到 `15-graphemes`）：中文、emoji 占的格数
    // 和终端里的程序算的一致。
    terminal.loadAddon(new UnicodeGraphemesAddon());
    terminal.open(host);
    terminalRef.current = terminal;
    const resized = terminal.onResize(({ cols, rows }) => setGrid({ cols, rows }));
    setGrid({ cols: terminal.cols, rows: terminal.rows });

    // WebGL 要等 `open()` 之后（要有挂在文档里的元素）。拿不到上下文会抛出来，上下文丢了会通知：
    // 两种情况都留给 xterm 自带的 DOM 渲染。
    let releaseGl: () => void = () => {};
    try {
      const before = new Set(host.querySelectorAll("canvas"));
      const webgl = new WebglAddon();
      webgl.onContextLoss(() => {
        webgl.dispose();
        setRenderer("dom");
      });
      terminal.loadAddon(webgl);
      releaseGl = glReleaser(host, before);
      setRenderer("webgl");
    } catch {
      setRenderer("dom");
    }

    let unmounted = false;
    // 要看的终端；换实例时由下面的 `show` 改。
    let wanted: string | null = null;
    let conn: Connection | null = null;

    const apply = (size: Size) => {
      if (terminal.cols === size.cols && terminal.rows === size.rows) return;
      const pinned = atBottom(terminal);
      terminal.resize(size.cols, size.rows);
      if (pinned) terminal.scrollToBottom();
    };

    const report = (size: Size, again: boolean) => {
      if (conn === null || conn.socket.readyState !== WebSocket.OPEN) return;
      if (!again && sameSize(conn.sent, size)) return;
      conn.socket.send(sizeMessage(size));
      conn.sent = size;
    };

    const sendFrames = (frames: Uint8Array<ArrayBuffer>[]) => {
      if (conn === null || conn.socket.readyState !== WebSocket.OPEN) return;
      for (const frame of frames) conn.socket.send(frame);
    };
    const typed = terminal.onData((data) => sendFrames(inputFrames(data)));
    const typedBinary = terminal.onBinary((data) => sendFrames(binaryFrames(data)));
    // Ctrl+\ 在 herdr 窗口里是「离开」，终端里的程序收不到；这里也不发。
    terminal.attachCustomKeyEventHandler(
      (event) => !(event.ctrlKey && !event.altKey && !event.metaKey && event.code === "Backslash"),
    );

    // 换实例不重建 xterm（重建会先露出空白、默认 80x24 的终端，再跳回面板尺寸，还要新开一个 WebGL
    // 上下文）：同一个终端换一条连接，新连接的第一批字节到了才在同一次写入里清屏 + 画新画面，
    // 中间一直留着旧画面。
    const drop = () => {
      if (conn === null) return;
      conn.done = true;
      conn.abort.abort();
      window.clearTimeout(conn.blank);
      conn.socket.close();
      conn.batcher.dispose();
      conn = null;
    };

    // 清掉上一个终端留下的画面（还没清过时）。
    const clearStale = (c: Connection) => {
      if (!c.fresh) return;
      c.fresh = false;
      terminal.write(RESET);
    };

    const showSnapshot = (c: Connection) => {
      api.terminal.screen(c.address, c.abort.signal).then(
        (reply) => {
          if (c.done) return;
          // 排在还没解析完的实时字节后面再清屏，否则它们会落在快照上。
          terminal.write("", () => {
            if (c.done) return;
            terminal.reset();
            terminal.write(reply.data.text.replace(/\r?\n/g, "\r\n"));
            setSnapshot(true);
          });
        },
        (err: unknown) => {
          if (c.done) return;
          setFailure({ err });
        },
      );
    };

    const connect = (address: string, size: Size) => {
      const socket = new WebSocket(`ws://${location.host}${streamPath(address, size)}`);
      socket.binaryType = "arraybuffer";
      const c: Connection = {
        address,
        socket,
        sent: size,
        batcher: new WriteBatcher((data) => {
          if (!c.fresh) {
            terminal.write(data);
            return;
          }
          c.fresh = false;
          window.clearTimeout(c.blank);
          terminal.write(replacing(data));
        }, timers),
        abort: new AbortController(),
        fresh: true,
        done: false,
        blank: undefined,
      };
      conn = c;
      socket.addEventListener("open", () => {
        if (c.done) return;
        setState("live");
        // 终端里一直没有输出时，不能一直挂着上一个终端的画面。
        c.blank = window.setTimeout(() => clearStale(c), STALE_PICTURE_MS);
        // 点实例进来就是要打字：焦点直接进终端。刚点过的实例按钮也让出焦点，只有页面别处的输入框
        // 正在用时不抢。
        if (!typingElsewhere(host)) terminal.focus();
        // 握手期间面板可能又变了。
        refit(false);
      });
      socket.addEventListener("message", (event: MessageEvent<ArrayBuffer | string>) => {
        if (c.done) return;
        if (typeof event.data === "string") {
          // 第一帧是 hc 实际给的尺寸：正常就是握手时要的那个，不一样时以它为准。
          const actual = parseSize(event.data);
          if (actual !== null && !sameSize(actual, c.sent)) apply(actual);
          return;
        }
        c.batcher.push(new Uint8Array(event.data));
      });
      socket.addEventListener("close", () => {
        if (c.done) return;
        setState("idle");
        c.batcher.flush();
        window.clearTimeout(c.blank);
        clearStale(c);
        showSnapshot(c);
      });
    };

    // 量面板 → 本地排版 → 告诉服务端（还没连上就带着这个尺寸去连）。`again`：尺寸没变也再说一遍
    // （见下面的 `reclaim`）。
    const refit = (again: boolean) => {
      if (unmounted) return;
      const size = clampSize(fit.proposeDimensions());
      // 面板还没排版（隐藏、宽高为 0）时量不出数，等 ResizeObserver 再叫。
      if (size === null) return;
      apply(size);
      if (conn !== null) report(size, again);
      else if (wanted !== null) connect(wanted, size);
    };

    let frame = 0;
    const refitSoon = (again: boolean) => {
      cancelAnimationFrame(frame);
      frame = requestAnimationFrame(() => refit(again));
    };
    controllerRef.current = {
      show(address) {
        drop();
        wanted = address;
        setState("connecting");
        setSnapshot(false);
        setFailure(null);
        refitSoon(false);
      },
      // 字体变了：格子大小跟着变，下一帧重新量（xterm 换字体后要重新测一次字宽）。
      refit: () => refitSoon(false),
    };
    let delay: number | undefined;
    const observer = new ResizeObserver(() => {
      window.clearTimeout(delay);
      delay = window.setTimeout(() => refitSoon(false), REFIT_DELAY_MS);
    });
    observer.observe(host);

    // 同一个终端别人也在看时（herdr 窗口、另一个标签页），最后发尺寸的说了算，而且 hc 不通知
    // 其它观看者。回到这一页时把自己的尺寸再说一遍，画面才和这里的行列对得上。
    const reclaim = () => {
      if (document.visibilityState !== "visible") return;
      refitSoon(true);
    };
    window.addEventListener("focus", reclaim);
    document.addEventListener("visibilitychange", reclaim);

    return () => {
      unmounted = true;
      controllerRef.current = null;
      drop();
      cancelAnimationFrame(frame);
      window.clearTimeout(delay);
      observer.disconnect();
      window.removeEventListener("focus", reclaim);
      document.removeEventListener("visibilitychange", reclaim);
      typed.dispose();
      typedBinary.dispose();
      resized.dispose();
      terminalRef.current = null;
      terminal.dispose();
      releaseGl();
      restore();
    };
  }, []);

  // 换实例：同一个终端换连接（见上面的 `drop`）。写在建终端的 effect 后面，首次挂载时它先跑。
  useEffect(() => {
    controllerRef.current?.show(address);
  }, [address]);

  // 设置改了（设置页、热键缩放、界面换明暗）：套到开着的终端上，再重新量行列。
  useEffect(() => {
    const terminal = terminalRef.current;
    if (terminal === null) return;
    const next = termOptions(settings, palette);
    // 逐项比较再赋值：xterm 对每个改动的选项都会重排或重画。
    const options = terminal.options as Record<string, unknown>;
    for (const [key, value] of Object.entries(next)) {
      if (options[key] !== value) options[key] = value;
    }
    controllerRef.current?.refit();
  }, [settings, palette]);

  // 缩放热键。捕获阶段挂在 window 上：比 xterm 的文本框和 App 的全局快捷键都早，拦下后它们收不到；
  // `preventDefault` 让 WebView（WebView2 / WebKitGTK / Chromium）不做整页缩放。
  useEffect(() => {
    const mac = isMac();
    const onKey = (event: KeyboardEvent) => {
      const action = zoomAction(event, mac);
      if (action === null) return;
      event.preventDefault();
      event.stopPropagation();
      updateSettings((previous) => zoomed(previous, action));
    };
    let carry = 0;
    const onWheel = (event: WheelEvent) => {
      // macOS 触控板的双指捏合也是带 ctrlKey 的滚轮事件，一并当缩放。
      if (!(event.ctrlKey || (mac && event.metaKey))) return;
      event.preventDefault();
      event.stopPropagation();
      const step = wheelZoom(carry, event.deltaY, event.deltaMode);
      carry = step.carry;
      if (step.steps === 0) return;
      updateSettings((previous) => {
        let next = previous;
        for (let i = 0; i < Math.abs(step.steps); i++) next = zoomed(next, step.steps > 0 ? "in" : "out");
        return next;
      });
    };
    window.addEventListener("keydown", onKey, true);
    window.addEventListener("wheel", onWheel, { capture: true, passive: false });
    return () => {
      window.removeEventListener("keydown", onKey, true);
      window.removeEventListener("wheel", onWheel, { capture: true });
    };
  }, [updateSettings]);

  const stateText = state === "live" ? t("Live") : state === "connecting" ? t("Connecting…") : t("Disconnected");

  return (
    <div className="term-page">
      <div className="term-bar">
        <span className="term-addr" title={address}>
          {label ?? t("Terminal")}
        </span>
        <span className={`term-state ${state}`}>{stateText}</span>
        {snapshot ? <span className="faint">{t("Snapshot, not live")}</span> : null}
        <span className="spacer" />
        {settings.zoom !== 0 ? (
          <span className="faint term-zoom" title={t("{key} resets the zoom", { key: isMac() ? "Cmd+0" : "Ctrl+0" })}>
            {t("Font {size}", { size: effectiveFontSize(settings) })}
          </span>
        ) : null}
        {onProfile === null ? null : (
          <button type="button" className="btn" id="term-profile" onClick={onProfile}>
            {t("Profile")}
          </button>
        )}
        <button type="button" className="btn" id="term-settings" onClick={onSettings}>
          {t("Terminal settings")}
        </button>
        <button type="button" className="btn" onClick={onClose}>
          {t("Back")}
        </button>
      </div>
      {failure === null ? null : (
        <div className="term-failure">
          <FailureText failure={failure} />
        </div>
      )}
      <div className="term-stage" data-theme-id={palette.id} style={{ background: palette.colors.background }}>
        <div
          className="term-host"
          ref={hostRef}
          data-renderer={renderer ?? undefined}
          data-cols={grid?.cols}
          data-rows={grid?.rows}
        />
      </div>
    </div>
  );
}
