// 终端面板（PLAN §4.23、§4.26）：向会话服务要一个句柄，给它一个挂载点，画提示层。xterm、WebGL、
// WebSocket 都归 `session/TermSessions.ts`，这里不碰。
//
// 页面上只有终端，没有顶栏（用户 2026-11-29）：连接正常时什么都不显示。断开、连不上、实例已退出时
// 才在终端区域上盖一层提示（`TermNotice`），说明原因和下一步，恢复后自动消失。
//
// 字体、光标、配色来自终端设置（`settings.ts`，设置页里改）；改了交给服务，套到所有开着的终端上。
// 缩放热键不在这里：全应用一份监听，在 `keys/`。
//
// 会话什么时候结束不归这里管（PLAN §4.26，架构评审 W1）：内容离开工作区模型时由工作区结束（经
// `panes/term.tsx` 的 `dispose`）。这里卸载只 `unmount`——面板移动、标签页停放也会卸载再挂载。

import type { ITerminalOptions } from "@xterm/xterm";
import { useEffect, useRef, useState } from "react";
import { useT } from "../i18n/I18nProvider";
import type { Theme } from "../shell/theme";
import { FailureText } from "../widgets/Failure";
import { linkModifierLabel } from "./links";
import { INITIAL_STATE, type Notice, type SessionState } from "./session/sessionState";
import { type TermHandle, termSessions } from "./session/TermSessions";
import { effectiveFontSize, type TermSettings, xtermCursorStyle } from "./settings";
import { resolveTheme, type TermTheme } from "./themes";
import { useTermSettings } from "./useTermSettings";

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

function isMac(): boolean {
  return /Mac|iPhone|iPad/.test(navigator.platform);
}

export interface TermPaneProps {
  address: string;
  /** 给人看的名字（title + 实例后缀，DESIGN 第 24 条），只用在提示层里；还不知道是谁时为 `null`。 */
  label: string | null;
  /** 界面明暗：配色选「跟随界面」时用来挑亮 / 暗终端配色。 */
  uiTheme: Theme;
  /** 工作区把这个面板标为聚焦：只有它在连上时拿焦点（改之前每个终端连上都抢）。 */
  focused: boolean;
  /** 所在标签页可见；为假时停放（关 WS、交还 WebGL，保留画面）。 */
  visible: boolean;
  /** 所在格子（面板 id）：同一格子换终端时，新会话接手这个格子的 xterm。 */
  slot: string;
  /** 实例自己退出后，提示层多一个「关闭面板」（PLAN §4.26「乐观退出」）。 */
  onClosePane?: () => void;
}

export function TermPane({ address, label, uiTheme, focused, visible, slot, onClosePane }: TermPaneProps) {
  const t = useT();
  const hostRef = useRef<HTMLDivElement>(null);
  const handleRef = useRef<TermHandle | null>(null);
  const [settings] = useTermSettings();
  const palette = resolveTheme(settings, uiTheme);
  const [state, setState] = useState<SessionState>(INITIAL_STATE);
  // 实例退出后左栏不再列出它、`label` 变回 `null`：提示里沿用这个地址最后一次知道的名字。
  const known = useRef<{ address: string; label: string } | null>(null);
  if (label !== null) known.current = { address, label };
  const name = label ?? (known.current?.address === address ? known.current.label : address);

  // 外观交给服务（写在打开会话之前：第一次建 xterm 就用上当前设置）。
  const linkTitle = t("Follow link ({key} + click)", { key: linkModifierLabel(isMac()) });
  const options = termOptions(settings, palette);
  const optionsKey = JSON.stringify(options);
  useEffect(() => {
    termSessions.configure({ options, linkTitle });
    // `options` 每次渲染都是新对象，按内容（`optionsKey`）决定要不要再套一次。
  }, [optionsKey, linkTitle]);

  // 挂上这个地址的会话。换终端时新会话接手这个格子的 xterm（见 TermSessions 的文件头），不闪；旧会话
  // 由工作区在它离开模型后结束。
  useEffect(() => {
    const host = hostRef.current;
    if (host === null) return;
    const handle = termSessions.open(address, { slot });
    handleRef.current = handle;
    const unsubscribe = handle.subscribe(setState);
    handle.mount(host);
    return () => {
      unsubscribe();
      handle.unmount();
      handleRef.current = null;
    };
  }, [address, slot]);

  // 标签页停放与恢复。
  useEffect(() => {
    handleRef.current?.setVisible(visible);
  }, [visible, address, slot]);

  // 聚焦：打开时、换终端后、工作区重新把焦点给它时。
  useEffect(() => {
    if (focused) handleRef.current?.focus();
  }, [focused, address]);

  return (
    <div className="term-page">
      <div
        className="term-stage"
        data-theme-id={palette.id}
        data-state={state.phase}
        style={{ background: palette.colors.background }}
      >
        <div
          className="term-host"
          ref={hostRef}
          data-renderer={state.renderer ?? undefined}
          data-cols={state.grid?.cols}
          data-rows={state.grid?.rows}
        />
        {state.notice === null ? null : (
          <TermNotice
            notice={state.notice}
            name={name}
            onClosePane={onClosePane}
            onReconnect={() => {
              handleRef.current?.reconnect();
              if (focused) handleRef.current?.focus();
            }}
          />
        )}
      </div>
    </div>
  );
}

/** 盖在终端上方的提示：原因 + 下一步。不抢焦点；「重新连接」从头连一次。 */
function TermNotice({
  notice,
  name,
  onReconnect,
  onClosePane,
}: {
  notice: Notice;
  name: string;
  onReconnect: () => void;
  onClosePane: (() => void) | undefined;
}) {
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
      {notice.kind === "exited" && onClosePane !== undefined ? (
        <button type="button" className="btn" onClick={onClosePane}>
          {t("Close pane")}
        </button>
      ) : null}
    </div>
  );
}
