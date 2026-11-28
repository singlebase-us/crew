// 终端查看页（PLAN §4.23）：把 `/api/terminals/<addr>/ws` 推来的字节写进 xterm。
//
// 面板多大终端就多大：FitAddon 量出面板能放多少行列，终端本地排成这个尺寸，并把它告诉服务端
// （握手时放在地址里，之后每次变化发一条尺寸消息），hc 那边的终端跟着排版。不做 CSS 缩放，
// 字号不随面板变。
//
// 默认只看：xterm 关着输入（`disableStdin`）。用户点「接管输入」后在同一条 WS 上发
// `{"claim":true}`，等服务端确认才打开输入；之后 `onData` 的字节作为二进制帧发出，服务端转成 hc 的
// 输入。释放（按钮或 Ctrl+\）、离开页面、断线都回到只看。
//
// 实时画面断掉之后退回到 M0 的快照（`/api/terminals/<addr>/screen`），免得只剩一块空屏。

import { FitAddon } from "@xterm/addon-fit";
import { UnicodeGraphemesAddon } from "@xterm/addon-unicode-graphemes";
import { WebglAddon } from "@xterm/addon-webgl";
import { type ITheme, Terminal } from "@xterm/xterm";
import { useCallback, useEffect, useRef, useState } from "react";
import { type Deferred } from "../api/client";
import { api } from "../api/endpoints";
import { useT } from "../i18n/I18nProvider";
import { FailureText } from "../widgets/Failure";
import { binaryFrames, claimMessage, inputFrames, parseClaimed } from "./input";
import { patchStyleNonce } from "./noncePatch";
import { clampSize, parseSize, sameSize, type Size, sizeMessage, streamPath } from "./size";
import { type BatchTimers, WriteBatcher } from "./writeBatch";
import "@xterm/xterm/css/xterm.css";

// 写实际的字体名：WebGL 渲染器把字形画进画布，读不了 `var(--mono)` 这种 CSS 变量。
const FONT_FAMILY = "'Cascadia Code', 'JetBrains Mono', 'SF Mono', Menlo, Consolas, 'DejaVu Sans Mono', monospace";
const FONT_SIZE = 13;
// 释放输入的键，和 herdr 窗口里离开 `hc attach` 的键一样。
const RELEASE_KEY = "Ctrl+\\";
// attach 不带历史（`history: 0`），这里留的是打开页面之后滚出屏幕的内容。
const SCROLLBACK = 5000;
// 拖动面板边框时等它停下来再排版：每发一次尺寸，终端里的程序就要整屏重排一次。
const REFIT_DELAY_MS = 80;
// 终端里的程序按深色背景配色，所以亮色主题下这块也保持深色；底色取暗色主题的 `--bg`，
// 画布周围不满一格的余量用同一个颜色填上。
const THEME: ITheme = {
  background: "#0B0C0E",
  foreground: "#E7E9EC",
  cursor: "#E7E9EC",
  cursorAccent: "#0B0C0E",
  selectionBackground: "#2E3238",
};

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
  onClose: () => void;
}

export function TerminalView({ address, label, onClose }: TerminalViewProps) {
  const t = useT();
  const hostRef = useRef<HTMLDivElement>(null);
  const terminalRef = useRef<Terminal | null>(null);
  const [state, setState] = useState<"connecting" | "live" | "idle">("connecting");
  const [snapshot, setSnapshot] = useState(false);
  const [failure, setFailure] = useState<Deferred | null>(null);
  // 给验证用的把手（`data-renderer` / `data-cols` / `data-rows`）：WebGL 渲染时 DOM 里没有逐行的元素可数。
  const [renderer, setRenderer] = useState<"webgl" | "dom" | null>(null);
  const [grid, setGrid] = useState<Size | null>(null);
  // 是否在接管输入：只跟服务端的确认走；`pending` 是发了请求还没回。
  const [claimed, setClaimed] = useState(false);
  const [pending, setPending] = useState(false);
  // effect 里的连接交给按钮用的句柄；没连上时为 `null`。
  const claimRef = useRef<((claim: boolean) => void) | null>(null);
  const claimButtonRef = useRef<HTMLButtonElement>(null);

  // 实时画面断掉之后取一次快照，写进同一个终端（替换掉残留画面）。
  const showSnapshot = useCallback(
    (signal: AbortSignal) => {
      api.terminal.screen(address, signal).then(
        (reply) => {
          const terminal = terminalRef.current;
          if (signal.aborted || terminal === null) return;
          // 排在还没解析完的实时字节后面再清屏，否则它们会落在快照上。
          terminal.write("", () => {
            if (signal.aborted || terminalRef.current !== terminal) return;
            terminal.reset();
            terminal.write(reply.data.text.replace(/\r?\n/g, "\r\n"));
            setSnapshot(true);
          });
        },
        (err: unknown) => {
          if (signal.aborted) return;
          setFailure({ err });
        },
      );
    },
    [address],
  );

  useEffect(() => {
    const host = hostRef.current;
    if (host === null) return;
    const restore = patchStyleNonce();
    const terminal = new Terminal({
      // `unicode.activeVersion` 是 proposed API，字素簇插件要用。
      allowProposedApi: true,
      convertEol: true,
      cursorBlink: false,
      disableStdin: true,
      scrollback: SCROLLBACK,
      fontFamily: FONT_FAMILY,
      fontSize: FONT_SIZE,
      theme: THEME,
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
    try {
      const webgl = new WebglAddon();
      webgl.onContextLoss(() => {
        webgl.dispose();
        setRenderer("dom");
      });
      terminal.loadAddon(webgl);
      setRenderer("webgl");
    } catch {
      setRenderer("dom");
    }

    const batcher = new WriteBatcher((data) => terminal.write(data), timers);
    const abort = new AbortController();
    let closed = false;
    let socket: WebSocket | null = null;
    // 最近一次告诉服务端的尺寸；一样的不重发。
    let sent: Size | null = null;

    const apply = (size: Size) => {
      if (terminal.cols === size.cols && terminal.rows === size.rows) return;
      const pinned = atBottom(terminal);
      terminal.resize(size.cols, size.rows);
      if (pinned) terminal.scrollToBottom();
    };

    const report = (size: Size, again: boolean) => {
      if (socket === null || socket.readyState !== WebSocket.OPEN) return;
      if (!again && sameSize(sent, size)) return;
      socket.send(sizeMessage(size));
      sent = size;
    };

    // 服务端确认之后才打开 / 关上输入；释放时把焦点还给按钮，键盘用户不会困在终端里。
    let inputOn = false;
    const setInput = (on: boolean) => {
      const was = inputOn;
      inputOn = on;
      terminal.options.disableStdin = !on;
      terminal.options.cursorBlink = on;
      setClaimed(on);
      setPending(false);
      if (on && !was) terminal.focus();
      if (!on && was && host.contains(document.activeElement)) claimButtonRef.current?.focus();
    };

    const sendFrames = (frames: Uint8Array<ArrayBuffer>[]) => {
      if (!inputOn || socket === null || socket.readyState !== WebSocket.OPEN) return;
      for (const frame of frames) socket.send(frame);
    };
    const typed = terminal.onData((data) => sendFrames(inputFrames(data)));
    const typedBinary = terminal.onBinary((data) => sendFrames(binaryFrames(data)));
    // Ctrl+\ 和 herdr 窗口里一样是「离开」：释放输入，不发进终端。
    terminal.attachCustomKeyEventHandler((event) => {
      if (event.type === "keydown" && event.ctrlKey && !event.altKey && !event.metaKey && event.code === "Backslash") {
        if (inputOn) claimRef.current?.(false);
        return false;
      }
      return true;
    });

    const connect = (size: Size) => {
      const opened = new WebSocket(`ws://${location.host}${streamPath(address, size)}`);
      opened.binaryType = "arraybuffer";
      socket = opened;
      sent = size;
      claimRef.current = null;
      opened.addEventListener("open", () => {
        if (closed) return;
        setState("live");
        claimRef.current = (claim) => {
          if (opened.readyState !== WebSocket.OPEN) return;
          setPending(true);
          opened.send(claimMessage(claim));
        };
        // 握手期间面板可能又变了。
        refit(false);
      });
      opened.addEventListener("message", (event: MessageEvent<ArrayBuffer | string>) => {
        if (closed) return;
        if (typeof event.data === "string") {
          const ack = parseClaimed(event.data);
          if (ack !== null) {
            setInput(ack);
            return;
          }
          // 第一帧是 hc 实际给的尺寸：正常就是握手时要的那个，不一样时以它为准。
          const actual = parseSize(event.data);
          if (actual !== null && !sameSize(actual, sent)) apply(actual);
          return;
        }
        batcher.push(new Uint8Array(event.data));
      });
      opened.addEventListener("close", () => {
        if (closed) return;
        // 连接断了，服务端那边的接管也就结束了。
        claimRef.current = null;
        setInput(false);
        setState("idle");
        batcher.flush();
        showSnapshot(abort.signal);
      });
    };

    // 量面板 → 本地排版 → 告诉服务端。`again`：尺寸没变也再说一遍（见下面的 `reclaim`）。
    const refit = (again: boolean) => {
      if (closed) return;
      const size = clampSize(fit.proposeDimensions());
      // 面板还没排版（隐藏、宽高为 0）时量不出数，等 ResizeObserver 再叫。
      if (size === null) return;
      apply(size);
      if (socket === null) connect(size);
      else report(size, again);
    };

    let frame = requestAnimationFrame(() => refit(false));
    let delay: number | undefined;
    const observer = new ResizeObserver(() => {
      window.clearTimeout(delay);
      delay = window.setTimeout(() => {
        cancelAnimationFrame(frame);
        frame = requestAnimationFrame(() => refit(false));
      }, REFIT_DELAY_MS);
    });
    observer.observe(host);

    // 同一个终端别人也在看时（herdr 窗口、另一个标签页），最后发尺寸的说了算，而且 hc 不通知
    // 其它观看者。回到这一页时把自己的尺寸再说一遍，画面才和这里的行列对得上。
    const reclaim = () => {
      if (document.visibilityState !== "visible") return;
      cancelAnimationFrame(frame);
      frame = requestAnimationFrame(() => refit(true));
    };
    window.addEventListener("focus", reclaim);
    document.addEventListener("visibilitychange", reclaim);

    return () => {
      closed = true;
      claimRef.current = null;
      abort.abort();
      cancelAnimationFrame(frame);
      window.clearTimeout(delay);
      observer.disconnect();
      window.removeEventListener("focus", reclaim);
      document.removeEventListener("visibilitychange", reclaim);
      socket?.close();
      batcher.dispose();
      typed.dispose();
      typedBinary.dispose();
      resized.dispose();
      terminalRef.current = null;
      terminal.dispose();
      restore();
    };
  }, [address, showSnapshot]);

  const stateText = state === "live" ? t("Live") : state === "connecting" ? t("Connecting…") : t("Disconnected");

  return (
    <div className="term-page">
      <div className="term-bar">
        <span className="term-addr" title={address}>
          {label ?? t("Terminal")}
        </span>
        <span className={`term-state ${state}`}>{stateText}</span>
        {snapshot ? <span className="faint">{t("Snapshot, not live")}</span> : null}
        {claimed ? <span className="term-typing">{t("Typing goes to the terminal; {key} releases it", { key: RELEASE_KEY })}</span> : null}
        <span className="spacer" />
        {/* 等确认时不用 disabled：按钮被禁用会丢掉焦点。 */}
        {state === "live" ? (
          <button
            type="button"
            className={claimed ? "btn primary" : "btn"}
            ref={claimButtonRef}
            aria-pressed={claimed}
            aria-busy={pending}
            onClick={() => {
              if (!pending) claimRef.current?.(!claimed);
            }}
          >
            {claimed ? t("Release input") : t("Take over input")}
          </button>
        ) : null}
        <button type="button" className="btn" onClick={onClose}>
          {t("Back")}
        </button>
      </div>
      {failure === null ? null : (
        <div className="term-failure">
          <FailureText failure={failure} />
        </div>
      )}
      <div className={claimed ? "term-stage claimed" : "term-stage"} style={{ background: THEME.background }}>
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
