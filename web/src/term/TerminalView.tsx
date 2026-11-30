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
// 页面上只有终端，没有顶栏（用户 2026-11-29）：连接正常时什么都不显示。断开、连不上、实例已退出时
// 才在终端区域上盖一层提示（`TermNotice`），说明原因和下一步，恢复后自动消失。断开后先用
// `/api/terminals/<addr>/screen` 判断原因：读得到画面 → 终端还在，马上重连（重连握手失败就是终端已退出，
// 画面换成它最后的快照）；连不上 serve → 退避重试；别的错误照原样显示 hint。

import { FitAddon } from "@xterm/addon-fit";
import { UnicodeGraphemesAddon } from "@xterm/addon-unicode-graphemes";
import { WebglAddon } from "@xterm/addon-webgl";
import { type ITerminalOptions, Terminal } from "@xterm/xterm";
import { useEffect, useRef, useState } from "react";
import { type Deferred, NetworkError } from "../api/client";
import { api } from "../api/endpoints";
import { useT } from "../i18n/I18nProvider";
import type { Theme } from "../shell/theme";
import { FailureText } from "../widgets/Failure";
import { binaryFrames, inputFrames } from "./input";
import { csiParam, KeyboardMode, modifiedEnter } from "./keyboard";
import { linkModifierLabel, openableUrl, opensLink } from "./links";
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
// 实时画面断了、终端还在：隔这么久重连（给服务端一点时间放掉旧连接）。
const RECONNECT_MS = 300;
// 连上不到这么久又断，算一次「刚连上就断」；连续 `MAX_QUICK_DROPS` 次就不再自动重连，免得来回闪。
const STABLE_MS = 3000;
const MAX_QUICK_DROPS = 3;
// 连不上 serve 时的重试间隔：1 s 起翻倍，最多 10 s。
const OFFLINE_RETRY_MS = 1000;
const OFFLINE_RETRY_MAX_MS = 10_000;

/** 盖在终端上的提示；连接正常时为 `null`，什么都不显示。 */
type Notice =
  /** 实时画面断了、终端还在。`retrying` 为假：刚连上就断了好几次，不再自动重连。 */
  | { kind: "lost"; retrying: boolean }
  /** 连不上 crew serve（关掉了，或者网络断了），在退避重试。 */
  | { kind: "offline" }
  /** 终端已经结束：画面是它最后的快照。 */
  | { kind: "exited" }
  /** 别的错误（终端不存在、cookie 失效…）：照原样显示 hint，不自动重试。 */
  | { kind: "failed"; failure: Deferred };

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
  /** 握手成功的时刻（`performance.now()`）；握手没成功为 `null`。 */
  opened: number | null;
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
  /** 给人看的名字（title + 实例后缀，DESIGN 第 24 条），只用在提示层里；还不知道是谁时为 `null`。 */
  label: string | null;
  /** 界面明暗：配色选「跟随界面」时用来挑亮 / 暗终端配色。 */
  uiTheme: Theme;
}

export function TerminalView({ address, label, uiTheme }: TerminalViewProps) {
  const hostRef = useRef<HTMLDivElement>(null);
  const terminalRef = useRef<Terminal | null>(null);
  const t = useT();
  const [settings, updateSettings] = useTermSettings();
  // 悬停链接时的提示；放 ref 里，换语言不用重建终端。
  const linkHint = useRef("");
  linkHint.current = t("Follow link ({key} + click)", { key: linkModifierLabel(isMac()) });
  const palette = resolveTheme(settings, uiTheme);
  // 建终端时用的初始选项；之后的变化由下面单独的 effect 套上去，不重建终端、不断开连接。
  const optionsRef = useRef(termOptions(settings, palette));
  optionsRef.current = termOptions(settings, palette);
  // 建终端的 effect 交出来的操作：换实例、换字体后重排。
  const controllerRef = useRef<Controller | null>(null);
  // 连接状态不显示，只作为 `.term-stage[data-state]` 给验证用。
  const [state, setState] = useState<"connecting" | "live" | "idle">("connecting");
  const [notice, setNotice] = useState<Notice | null>(null);
  // 实例退出后左栏不再列出它、`label` 变回 `null`：提示里沿用这个地址最后一次知道的名字。
  const known = useRef<{ address: string; label: string } | null>(null);
  if (label !== null) known.current = { address, label };
  const name = label ?? (known.current?.address === address ? known.current.label : address);
  // 给验证用的把手（`data-renderer` / `data-cols` / `data-rows`）：WebGL 渲染时 DOM 里没有逐行的元素可数。
  const [renderer, setRenderer] = useState<"webgl" | "dom" | null>(null);
  const [grid, setGrid] = useState<Size | null>(null);

  useEffect(() => {
    const host = hostRef.current;
    if (host === null) return;
    const restore = patchStyleNonce();
    const mac = isMac();
    const terminal = new Terminal({
      // `unicode.activeVersion` 是 proposed API，字素簇插件要用。
      allowProposedApi: true,
      convertEol: true,
      cursorBlink: false,
      scrollback: SCROLLBACK,
      // OSC 8 链接：不设时 xterm 先弹 confirm 再开；这里按 VS Code 的习惯 Ctrl/Cmd+单击直接开，
      // 只开 http / https（见 links.ts）。下划线和手形指针是 xterm 自带的悬停样式。
      linkHandler: {
        activate: (event, text) => {
          if (!opensLink(event, mac)) return;
          const url = openableUrl(text);
          if (url !== null) window.open(url, "_blank", "noopener,noreferrer");
        },
        hover: () => host.setAttribute("title", linkHint.current),
        leave: () => host.removeAttribute("title"),
      },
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
    // 连续「刚连上就断」的次数、连不上 serve 的连续次数、排着的重连。
    let quickDrops = 0;
    let offline = 0;
    let retry: number | undefined;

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
    // 终端里程序的键盘模式（kitty 键盘协议、modifyOtherKeys），hc 原样转来，见 keyboard.ts。
    // 只记不拦（返回 false）：xterm 自己不处理这些序列。RIS（换终端时也写）回到默认。
    const keyboard = new KeyboardMode();
    const modeHandlers = [
      terminal.parser.registerCsiHandler({ prefix: "=", final: "u" }, (params) => {
        keyboard.set(csiParam(params, 0, 0), csiParam(params, 1, 1));
        return false;
      }),
      terminal.parser.registerCsiHandler({ prefix: ">", final: "u" }, (params) => {
        keyboard.push(csiParam(params, 0, 0));
        return false;
      }),
      terminal.parser.registerCsiHandler({ prefix: "<", final: "u" }, (params) => {
        keyboard.pop(csiParam(params, 0, 1));
        return false;
      }),
      terminal.parser.registerCsiHandler({ prefix: ">", final: "m" }, (params) => {
        if (csiParam(params, 0, 0) === 4) keyboard.otherKeys = csiParam(params, 1, 0);
        return false;
      }),
      terminal.parser.registerEscHandler({ final: "c" }, () => {
        keyboard.reset();
        return false;
      }),
    ];
    terminal.attachCustomKeyEventHandler((event) => {
      // Ctrl+\ 在 herdr 窗口里是「离开」，终端里的程序收不到；这里也不发。
      if (event.ctrlKey && !event.altKey && !event.metaKey && event.code === "Backslash") return false;
      // Shift+Enter 等：xterm 一律发 \r，程序分不出换行和提交；按 hc 的编码发（用户 2026-11-30）。
      const enter = modifiedEnter(event, keyboard);
      if (enter === null) return true;
      if (event.type === "keydown") {
        event.preventDefault();
        terminal.input(enter, true);
      }
      return false;
    });

    // 换实例不重建 xterm（重建会先露出空白、默认 80x24 的终端，再跳回面板尺寸，还要新开一个 WebGL
    // 上下文）：同一个终端换一条连接，新连接的第一批字节到了才在同一次写入里清屏 + 画新画面，
    // 中间一直留着旧画面。
    const drop = () => {
      window.clearTimeout(retry);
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

    // 丢掉这条连接，`ms` 之后对同一个终端重连（新连接的第一批字节到了才换掉现在的画面）。
    const reconnect = (c: Connection, ms: number) => {
      window.clearTimeout(retry);
      retry = window.setTimeout(() => {
        if (unmounted || conn !== c) return;
        drop();
        refitSoon(false);
      }, ms);
    };

    // 连接断了或握手没成：读一次 `/screen` 判断原因（见文件头），决定提示和要不要重连。
    const diagnose = (c: Connection) => {
      const lived = c.opened === null ? null : performance.now() - c.opened;
      api.terminal.screen(c.address, c.abort.signal).then(
        (reply) => {
          if (c.done) return;
          offline = 0;
          const snapshot = () =>
            // 排在还没解析完的实时字节后面再清屏，否则它们会落在快照上。
            terminal.write("", () => {
              if (c.done) return;
              terminal.reset();
              terminal.write(reply.data.text.replace(/\r?\n/g, "\r\n"));
            });
          // 握手没成、画面却读得到：hc 不让 attach，终端已经结束了。
          if (lived === null) {
            snapshot();
            setNotice({ kind: "exited" });
            return;
          }
          quickDrops = lived < STABLE_MS ? quickDrops + 1 : 0;
          if (quickDrops >= MAX_QUICK_DROPS) {
            snapshot();
            setNotice({ kind: "lost", retrying: false });
            return;
          }
          // 马上重连：留着刚才的实时画面（快照不带颜色，换上去反而闪一下）。
          setNotice({ kind: "lost", retrying: true });
          reconnect(c, RECONNECT_MS);
        },
        (err: unknown) => {
          if (c.done) return;
          if (err instanceof NetworkError) {
            setNotice({ kind: "offline" });
            reconnect(c, Math.min(OFFLINE_RETRY_MS * 2 ** offline, OFFLINE_RETRY_MAX_MS));
            offline += 1;
            return;
          }
          setNotice({ kind: "failed", failure: { err } });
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
        opened: null,
      };
      conn = c;
      socket.addEventListener("open", () => {
        if (c.done) return;
        c.opened = performance.now();
        offline = 0;
        setState("live");
        // 恢复了：提示自动消失。
        setNotice(null);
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
        diagnose(c);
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
        setNotice(null);
        quickDrops = 0;
        offline = 0;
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
      for (const handler of modeHandlers) handler.dispose();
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

  return (
    <div className="term-page">
      <div
        className="term-stage"
        data-theme-id={palette.id}
        data-state={state}
        style={{ background: palette.colors.background }}
      >
        <div
          className="term-host"
          ref={hostRef}
          data-renderer={renderer ?? undefined}
          data-cols={grid?.cols}
          data-rows={grid?.rows}
        />
        {notice === null ? null : (
          <TermNotice
            notice={notice}
            name={name}
            onReconnect={() => controllerRef.current?.show(address)}
          />
        )}
      </div>
    </div>
  );
}

/** 盖在终端上方的提示：原因 + 下一步。不抢焦点；「重新连接」从头连一次。 */
function TermNotice({ notice, name, onReconnect }: { notice: Notice; name: string; onReconnect: () => void }) {
  const t = useT();
  const urgent = notice.kind === "exited" || notice.kind === "failed";
  return (
    <div className={`term-notice ${notice.kind}`} role={urgent ? "alert" : "status"}>
      {notice.kind === "failed" ? (
        <FailureText failure={notice.failure} />
      ) : (
        <>
          <p className="term-notice-title">
            {notice.kind === "lost"
              ? t("Lost the live view of {name}", { name })
              : notice.kind === "offline"
                ? t("Cannot reach crew serve")
                : t("{name} has exited", { name })}
          </p>
          <p className="term-notice-hint">
            {notice.kind === "lost"
              ? notice.retrying
                ? t("Reconnecting…")
                : t("It dropped several times right after connecting; this is its last screen.")
              : notice.kind === "offline"
                ? t("Retrying in a few seconds. If crew serve or the desktop app was closed, start it again.")
                : t("This is its last screen. Pick another instance in the sidebar.")}
          </p>
        </>
      )}
      {notice.kind === "lost" && notice.retrying ? null : (
        <button type="button" className="btn" onClick={onReconnect}>
          {t("Reconnect")}
        </button>
      )}
    </div>
  );
}
