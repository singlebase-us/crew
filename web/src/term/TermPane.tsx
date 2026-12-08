// 终端面板（PLAN §4.23、§4.26）：向会话服务要一个句柄，给它一个挂载点，画提示层。xterm、WebGL、
// WebSocket 都归 `session/TermSessions.ts`，这里不碰。
//
// 页面上只有终端，没有顶栏（用户 2026-11-29）：连接正常时什么都不显示。断开超过 1 秒、连不上 serve、
// 别的错误时才在终端区域上盖一层提示（`TermNotice`），说明原因和下一步，恢复后自动消失。终端自己退出
// 不画任何东西：格子由工作区直接移除（§4.26 交互模型 v2 X1）。
//
// 字体、光标、配色来自终端设置（`settings.ts`，设置页里改）；改了交给服务，套到所有开着的终端上。
// 缩放热键不在这里：全应用一份监听，在 `keys/`。
//
// 会话什么时候结束不归这里管（PLAN §4.26，架构评审 W1）：内容离开工作区模型时由工作区结束（经
// `panes/term.tsx` 的 `dispose`）。这里卸载只 `unmount`——面板移动、标签页停放也会卸载再挂载。

import type { ITerminalOptions } from "@xterm/xterm";
import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { useT } from "../i18n/I18nProvider";
import type { Theme } from "../shell/theme";
import { ContextMenu, type MenuRequest } from "../widgets/ContextMenu";
import { FailureText } from "../widgets/Failure";
import { copyText, pasteText, systemClipboard } from "./clipboard";
import { linkModifierLabel } from "./links";
import { termMenuItems } from "./menu";
import { INITIAL_STATE, type Notice, type SessionState } from "./session/sessionState";
import { type TermHandle, termSessions } from "./session/TermSessions";
import { effectiveFontSize, termFontStack, type TermSettings, xtermCursorStyle, xtermScrollback } from "./settings";
import { resolveTheme, type TermTheme } from "./themes";
import { useTermSettings } from "./useTermSettings";

/** 设置 + 配色 → xterm 的选项。 */
function termOptions(settings: TermSettings, palette: TermTheme): ITerminalOptions {
  return {
    fontFamily: termFontStack(settings),
    fontSize: effectiveFontSize(settings),
    lineHeight: settings.lineHeight,
    letterSpacing: settings.letterSpacing,
    fontWeight: settings.fontWeight,
    fontWeightBold: settings.fontWeightBold,
    cursorStyle: xtermCursorStyle(settings.cursorStyle),
    cursorBlink: settings.cursorBlink,
    // 用户设的行数（`terminal.scrollback`），运行中改也一样生效：`restyle` 逐项比较后赋值。
    // xterm 的数组长度上限（2^32 − 1）在这里夹住，文件里的值本身不设上限。
    scrollback: xtermScrollback(settings.scrollback),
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
  /** 所在标签页可见；为假时停放（关 WS，保留画面；打开的终端多了或闲置久了会被淘汰，见 `liveBudget.ts`）。 */
  visible: boolean;
  /** 所在格子（面板 id）：同一格子换终端时，新会话接手这个格子的 xterm。 */
  slot: string;
  /**
   * 剪贴板读 / 写被拒时（桌面外壳可能没放开，见 `./clipboard.ts`）：`panes/term.tsx` 接到 toast 上；
   * `term/` 不能 import `shell/`，所以提示由外面给。
   */
  onClipboardError?(action: "copy" | "paste"): void;
}

export function TermPane({ address, label, uiTheme, focused, visible, slot, onClipboardError }: TermPaneProps) {
  const t = useT();
  const hostRef = useRef<HTMLDivElement>(null);
  const handleRef = useRef<TermHandle | null>(null);
  const [settings] = useTermSettings();
  const palette = resolveTheme(settings, uiTheme);
  const [state, setState] = useState<SessionState>(INITIAL_STATE);
  // 左栏暂时读不到它（轮询失败、刚接回）时 `label` 为 `null`：提示里沿用这个地址最后一次知道的名字。
  const known = useRef<{ address: string; label: string } | null>(null);
  if (label !== null) known.current = { address, label };
  const name = label ?? (known.current?.address === address ? known.current.label : address);

  // 外观交给服务（写在打开会话之前：第一次建 xterm 就用上当前设置）。用 layout effect，和下面打开会话的
  // layout effect 同一批、排在它前面：普通 effect 要等打开之后才跑，第一个终端会先按默认设置建（渲染器选
  // DOM 的用户也会先建一个 WebGL 上下文）。
  const linkTitle = t("Follow link ({key} + click)", { key: linkModifierLabel(isMac()) });
  const options = termOptions(settings, palette);
  const optionsKey = JSON.stringify(options);
  const gpu = settings.gpuAcceleration;
  useLayoutEffect(() => {
    termSessions.configure({ options, gpu, linkTitle });
    // `options` 每次渲染都是新对象，按内容（`optionsKey`）决定要不要再套一次。
  }, [optionsKey, gpu, linkTitle]);

  // 挂上这个地址的会话。换终端时新会话接手这个格子的 xterm（见 TermSessions 的文件头），不闪；旧会话
  // 由工作区在它离开模型后结束。和下面的停放 / 恢复一样放在 layout effect：要排在它前面。
  useLayoutEffect(() => {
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

  // 标签页停放与恢复。恢复要在这一帧画出来之前做（layout effect）：被淘汰过的终端要新建 xterm 与 WebGL；放到普通
  // effect 里，切回来的第一帧就是一块空白（逐帧截图实测），之后才画出来。
  useLayoutEffect(() => {
    handleRef.current?.setVisible(visible);
  }, [visible, address, slot]);

  // 聚焦：打开时、换终端后、工作区重新把焦点给它时。
  useEffect(() => {
    if (focused) handleRef.current?.focus();
  }, [focused, address]);

  // 点一下这个格子（包括已经聚焦着的）= 想用它：断开等退避时立刻重连一次（`TermHandle.focus` → nudge，
  // V2 评审 P3）。没聚焦的格子由工作区换焦点时同样会调 `focus`；先到的那次已经把排着的重连取消了，后一次什么都不做。
  // 右键：app 自己的菜单（用户 2026-12-03）。xterm 自己的 `contextmenu` 处理器挂在 `.xterm` 上，先跑
  // （它把光标下的词选上、把文字塞进 textarea），所以这里读到的是这一下之后的状态；这里 `preventDefault`
  // 挡掉浏览器原生菜单（默认动作在事件走完之后才发生，React 的监听挂在根节点上仍来得及）。
  const [menu, setMenu] = useState<MenuRequest | null>(null);
  const openMenu = (x: number, y: number) => {
    const handle = handleRef.current;
    if (handle === null) return;
    const clipboard = systemClipboard();
    setMenu({
      x,
      y,
      label: t("Terminal actions"),
      items: termMenuItems(
        { hasSelection: handle.hasSelection() },
        {
          copy: () => {
            void copyText(handle.selection(), clipboard).then((ok) => {
              if (!ok) onClipboardError?.("copy");
            });
          },
          paste: () => {
            void pasteText(clipboard, (text) => handle.paste(text)).then((ok) => {
              if (!ok) onClipboardError?.("paste");
            });
          },
          selectAll: () => handle.selectAll(),
          clear: () => handle.clear(),
        },
      ),
    });
  };
  const closeMenu = useCallback(() => {
    setMenu(null);
    // 菜单拿着焦点（打开时聚焦第一项）：关掉之后还给终端，接着敲。
    handleRef.current?.focus();
  }, []);

  return (
    <div
      className="term-page"
      onPointerDown={() => handleRef.current?.focus()}
      onContextMenu={(event) => {
        event.preventDefault();
        event.stopPropagation();
        openMenu(event.clientX, event.clientY);
      }}
      // Shift+F10 / 菜单键：和左栏行、面板标题栏一样能用键盘开菜单。捕获阶段拦下，xterm 收不到这条键。
      onKeyDownCapture={(event) => {
        if (event.key !== "ContextMenu" && !(event.shiftKey && event.key === "F10")) return;
        event.preventDefault();
        event.stopPropagation();
        const rect = event.currentTarget.getBoundingClientRect();
        openMenu(rect.left + rect.width / 2, rect.top + rect.height / 2);
      }}
    >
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
            onReconnect={() => {
              handleRef.current?.reconnect();
              if (focused) handleRef.current?.focus();
            }}
          />
        )}
      </div>
      {menu === null ? null : <ContextMenu menu={menu} onClose={closeMenu} />}
    </div>
  );
}

/** 盖在终端上方的提示：原因 + 下一步。不抢焦点；「重新连接」从头连一次。 */
function TermNotice({
  notice,
  name,
  onReconnect,
}: {
  notice: Notice;
  name: string;
  onReconnect: () => void;
}) {
  const t = useT();
  return (
    <div className={`term-notice ${notice.kind}`} role={notice.kind === "failed" ? "alert" : "status"}>
      {notice.kind === "failed" ? (
        <FailureText failure={notice.failure} />
      ) : (
        <>
          <p className="term-notice-title">
            {notice.kind === "lost" ? t("Lost the live view of {name}", { name }) : t("Cannot reach crew serve")}
          </p>
          <p className="term-notice-hint">
            {notice.kind === "lost"
              ? t("Reconnecting…")
              : t("Retrying in a few seconds. If crew serve or the desktop app was closed, start it again.")}
          </p>
        </>
      )}
      {notice.kind === "lost" ? null : (
        <button type="button" className="btn" onClick={onReconnect}>
          {t("Reconnect")}
        </button>
      )}
    </div>
  );
}
