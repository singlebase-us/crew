// 终端查看页（PLAN §4.23 M1）：把 `/api/terminals/<addr>/ws` 推来的字节写进 xterm。
//
// 只读：xterm 关掉了输入（`disableStdin`），WS 上也不发任何帧（M2 才做接管）。
// 画面尺寸由 hc 说了算（`observe: true` 时它忽略请求的 cols/rows），所以这里不改终端的
// cols/rows，只用 FitAddon 量出面板能放多少格，必要时整体缩小显示。
//
// 实时画面断掉之后退回到 M0 的快照（`/api/terminals/<addr>/screen`），免得只剩一块空屏。

import { FitAddon } from "@xterm/addon-fit";
import { Terminal } from "@xterm/xterm";
import { useCallback, useEffect, useRef, useState } from "react";
import { type Deferred } from "../api/client";
import { api } from "../api/endpoints";
import { useT } from "../i18n/I18nProvider";
import { FailureText } from "../widgets/Failure";
import { patchStyleNonce } from "./noncePatch";
import { parseSize, type Size } from "./size";
import "@xterm/xterm/css/xterm.css";

/** 面板放不下整块画面时等比缩小；放得下就按原尺寸显示（不改终端的行列数）。 */
function applyScale(host: HTMLElement, fit: FitAddon, size: Size | null): void {
  if (size === null) {
    host.style.transform = "";
    return;
  }
  const panel = fit.proposeDimensions();
  const scale = panel === undefined ? 1 : Math.min(1, panel.cols / size.cols, panel.rows / size.rows);
  host.style.transform = scale < 1 ? `scale(${scale})` : "";
}

export interface TerminalViewProps {
  address: string;
  /** 给人看的名字（title + 实例后缀，DESIGN 第 24 条）；还不知道是谁时为 `null`。地址只进悬浮提示。 */
  label: string | null;
  onClose: () => void;
}

export function TerminalView({ address, label, onClose }: TerminalViewProps) {
  const t = useT();
  const stageRef = useRef<HTMLDivElement>(null);
  const hostRef = useRef<HTMLDivElement>(null);
  const terminalRef = useRef<Terminal | null>(null);
  const [state, setState] = useState<"connecting" | "live" | "idle">("connecting");
  const [snapshot, setSnapshot] = useState(false);
  const [failure, setFailure] = useState<Deferred | null>(null);

  // 实时画面断掉之后取一次快照，写进同一个终端（替换掉残留画面）。
  const showSnapshot = useCallback(
    (signal: AbortSignal) => {
      api.terminal.screen(address, signal).then(
        (reply) => {
          const terminal = terminalRef.current;
          if (signal.aborted || terminal === null) return;
          terminal.reset();
          terminal.write(reply.data.text.replace(/\r?\n/g, "\r\n"));
          setSnapshot(true);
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
      convertEol: true,
      cursorBlink: false,
      disableStdin: true,
      // 只读画面：不留滚动历史，行数就等于终端行数。
      scrollback: 0,
      fontFamily: "var(--mono)",
      fontSize: 13,
    });
    const fit = new FitAddon();
    terminal.loadAddon(fit);
    terminal.open(host);
    terminalRef.current = terminal;
    let size: Size | null = null;
    const rescale = () => applyScale(host, fit, size);
    rescale();
    window.addEventListener("resize", rescale);

    const abort = new AbortController();
    let closed = false;
    const socket = new WebSocket(`ws://${location.host}/api/terminals/${address}/ws`);
    socket.binaryType = "arraybuffer";
    socket.addEventListener("open", () => {
      if (!closed) setState("live");
    });
    socket.addEventListener("message", (event: MessageEvent<ArrayBuffer | string>) => {
      if (closed) return;
      if (typeof event.data === "string") {
        const next = parseSize(event.data);
        if (next !== null) {
          size = next;
          terminal.resize(next.cols, next.rows);
          rescale();
        }
        return;
      }
      terminal.write(new Uint8Array(event.data));
    });
    socket.addEventListener("close", () => {
      if (closed) return;
      setState("idle");
      showSnapshot(abort.signal);
    });

    return () => {
      closed = true;
      abort.abort();
      socket.close();
      window.removeEventListener("resize", rescale);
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
        <span className="spacer" />
        <button type="button" className="btn" onClick={onClose}>
          {t("Back")}
        </button>
      </div>
      {failure === null ? null : (
        <div className="term-failure">
          <FailureText failure={failure} />
        </div>
      )}
      <div className="term-stage" ref={stageRef}>
        <div className="term-host" ref={hostRef} />
      </div>
    </div>
  );
}
