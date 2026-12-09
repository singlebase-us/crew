// 终端会话服务（PLAN §4.26）：每个地址一个会话，持有 xterm、WebGL、终端流（`link.ts`）、尺寸与重连。
// 会话不属于 React 组件：面板（`TermPane`）只拿一个句柄，给它一个挂载点、画提示层；面板卸载再挂到
// 别处时，服务把 `terminal.element` 搬过去，连接不断。全应用只有 `term/session/` 打开终端流、
// `new Terminal`（`web/src/arch.test.ts` 检查）。
//
// 面板多大终端就多大：FitAddon 量出挂载点能放多少行列，终端本地排成这个尺寸，并把它告诉服务端
// （握手时放在地址里，之后每次变化发一条尺寸消息），hc 那边的终端跟着排版。不做 CSS 缩放。
//
// 终端就是用来输入的：`onData` 的字节作为二进制帧发出，服务端转成 hc 的输入。没有「接管 / 释放」
// （用户 2026-11-28）；Ctrl+\ 不发（见 `input.ts` 的 `DETACH_KEY`）。焦点只在工作区要求时给
// （`TermHandle.focus`）：改之前每个终端连上就抢焦点，多开几个就互相抢（D2）。
// 复制粘贴的键位跟着页面所在的操作系统走，不是按 serve 跑在哪（`../clipboardKeys.ts`，用户 2026-12-04）。
//
// 会话什么时候结束由工作区决定（PLAN §4.26，架构评审 W1）：内容从模型里消失时，`panes/term.tsx` 的
// `dispose` 调 `release(address)`。面板组件卸载只 `unmount`——面板移动、标签页停放都会卸载再挂载，
// 那不是结束。所以句柄上没有 `release`，面板想结束也结束不了。
//
// xterm 跟着格子走（`slot` = 面板 id，架构评审 W4）：同一个格子里换终端（左栏点另一个实例）时，新会话
// 挂上去就直接接手这个格子里上一个会话的 xterm 与 WebGL 上下文，不重建——重建会先露出空白、默认 80x24
// 的终端再跳回面板尺寸，还要新开一个 WebGL 上下文。新连接的第一批字节到了才在同一次写入里清屏 + 画
// 新画面，中间一直留着旧画面。被接手的旧会话随后由工作区结束。接手不靠计时器；「不闪」依赖 React
// 在同一次提交里先跑子组件（面板）的 effect、再跑父组件（App 的 `dispose`）的 effect，这是 React
// 保证的顺序；顺序不对时结果仍然正确，只是多建一个 xterm（评审 A7）。格子的登记见 `slots.ts`：会话
// 搬到别的格子后，旧格子不会再把它的 xterm 交给别人（评审 A3）。
//
// 断开后的处理见 `sessionState.ts`。终端结束了（关闭码 4000，或断开后 `/screen` 404；评审 P2 2026-12-02）时会话不再重连，
// 通知 `onEnded` 的订阅者（`panes/term.tsx`），由工作区移除格子（§4.26 交互模型 v2 X1）；这里不留最后
// 画面、不盖提示。

import { FitAddon } from "@xterm/addon-fit";
import { UnicodeGraphemesAddon } from "@xterm/addon-unicode-graphemes";
import { WebLinksAddon } from "@xterm/addon-web-links";
import { WebglAddon } from "@xterm/addon-webgl";
import { type IDisposable, type ITerminalOptions, Terminal } from "@xterm/xterm";
import { HttpError, NetworkError } from "../../api/client";
import { api } from "../../api/endpoints";
import { clipboardAction, platformOf } from "../clipboardKeys";
import { copyText, systemClipboard } from "../clipboard";
import { binaryFrames, inputFrames } from "../input";
import { csiParam, KeyboardMode, modifiedEnter } from "../keyboard";
import { gestureSpan, InputWindow } from "../userInput";
import { linkToOpen } from "../links";
import { patchStyleNonce } from "../noncePatch";
import { type Display, displayOf, displayParams, refitFrames } from "../display";
import { cwdFromOsc } from "../osc";
import { clampSize, HISTORY_LINES, historyLines, parseSize, sameSize, type Size, streamPath } from "../size";
import { type BatchTimers, ReplayHold, RESET, WriteBatcher } from "../writeBatch";
import { type LiveEntry, type Touch, toEvict, touched } from "./liveBudget";
import {
  afterDrop,
  exitOf,
  INITIAL_STATE,
  NO_RETRIES,
  type Notice,
  noticeDelayMs,
  nudgeNow,
  type Probe,
  type RetryCount,
  type SessionState,
} from "./sessionState";
import { mayTakeFocus } from "./focusPolicy";
import { AtlasWatch, wantsGl } from "./glAtlas";
import type { GpuAcceleration } from "../../prefs/appToml";
import { HandshakeGate } from "./gate";
import { CLOSED_LINK, openLink, type TermLink } from "./link";
import { donorFor, moveSlot, occupy, vacate } from "./slots";
import { pointRect, pointerHints } from "../../widgets/pointerHint.ts";
import "@xterm/xterm/css/xterm.css";

// 终端保留多少行滚动内容，也是每次握手带的 `history`（PLAN §4.26 WB2）：切回停放的标签页、断线重连
// 都重新 attach，服务端把这段历史一起重放，所以走开再回来还能往上滚到切走前的输出。
// 用户设的行数在 `look.options.scrollback`（`terminal.scrollback`，§4.36.2）；这里是没给时的底。
const SCROLLBACK = HISTORY_LINES;
// 拖动面板边框时等它停下来再排版：每发一次尺寸，终端里的程序就要整屏重排一次。
const REFIT_DELAY_MS = 80;
// 新连接一直没有输出时，等这么久就清掉上一个终端的画面。
const STALE_PICTURE_MS = 400;

/** 面板手里的句柄。会话不随组件卸载而结束；结束它的是工作区（`TermSessions.release`）。 */
export interface TermHandle {
  readonly address: string;
  /** 把终端挂到这个元素里；面板尺寸由它量。这个格子里有上一个会话的 xterm 就接手，否则新建。 */
  mount(host: HTMLElement): void;
  /** 面板卸载：停止量尺寸；终端和连接都留着。 */
  unmount(): void;
  /**
   * `false` = 停放：关 WS，保留 xterm、画面与 WebGL，超出活终端预算或闲置满 TTL 时才淘汰（`liveBudget.ts`）；
   * `true` 时重连，被淘汰的先新建 xterm，靠握手的 history 补回画面与滚动历史。
   */
  setVisible(visible: boolean): void;
  /**
   * 工作区把这个面板标为聚焦、或用户点了它：现在连着就给终端焦点，否则连上时给（别处的输入框正在用时不抢）；
   * 断开等退避时顺便立刻重连一次。
   */
  focus(): void;
  /** 订阅状态；订阅时立刻推一次当前状态。返回退订函数。 */
  subscribe(listener: (state: SessionState) => void): () => void;
  /** 「重新连接」：从头连一次，清掉重试计数。 */
  reconnect(): void;
  /** 有选区没有（右键菜单的「复制」据此可用）。 */
  hasSelection(): boolean;
  /** 选区里的文字（xterm 已经按画面折好行）。 */
  selection(): string;
  /** 全选画面与回滚内容，焦点还给终端。 */
  selectAll(): void;
  /** 清掉画面与回滚内容，焦点还给终端；不发任何东西给终端里的程序。 */
  clear(): void;
  /** 把文字交给终端，和用户粘贴一样：xterm 按程序的括号粘贴模式编码，经 `onData` 发给 hc。 */
  paste(data: string): void;
}

/** 全部终端共用的外观设置（终端设置 + 配色）、渲染器与悬停链接的提示。 */
export interface TermLook {
  options: ITerminalOptions;
  /** 用不用 WebGL（`terminal.gpu_acceleration`）。 */
  gpu: GpuAcceleration;
  /** 悬停在链接上时的提示（跟界面语言），经统一提示组件画在指针下方（`widgets/pointerHint.ts`）。 */
  linkTitle: string;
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

/**
 * 单击了终端里的一个链接（OSC 8 或认出来的纯文本地址）：Ctrl / Cmd+单击、而且是 http / https 才打开。
 * 打开用新窗口请求：桌面外壳拦下它交给系统默认浏览器（`desktop/src/page.rs` 的 `new_window`）。
 */
function activateLink(event: MouseEvent, text: string, mac: boolean): void {
  const url = linkToOpen(event, text, mac);
  if (url !== null) window.open(url, "_blank", "noopener,noreferrer");
}

/** 焦点在终端以外的可输入控件里（输入框、下拉框、可编辑区域）。 */
function typingElsewhere(host: HTMLElement | null): boolean {
  const active = document.activeElement;
  if (!(active instanceof HTMLElement) || (host !== null && host.contains(active))) return false;
  return active.isContentEditable || active.matches("input, textarea, select");
}

/** 焦点在左栏行上（键盘在左栏行走；`#aside .row` 是 verify-crew 的稳定句柄）。 */
function onSidebarRow(host: HTMLElement | null): boolean {
  const active = document.activeElement;
  if (!(active instanceof HTMLElement) || (host !== null && host.contains(active))) return false;
  return active.closest("#aside .row") !== null;
}

/** 在用 WebGL 的终端：图集合并后全部重传贴图（`glAtlas.ts`）。 */
const atlasWatch = new AtlasWatch();
/** 这个页面里 WebGL 加载失败过：`auto` 时不再试，直到设置改了（VS Code 的 `_suggestedRendererType`）。 */
let glFailed = false;

/**
 * WebGL 插件 dispose 只摘掉画布，上下文要等垃圾回收；浏览器对同时存在的上下文数有上限（Chromium 16
 * 个），反复开关终端会把最早的挤掉。所以交还时主动 `loseContext`。`before` 是加载插件之前已有的画布：
 * 之后多出来的都已经有上下文，这里 `getContext("webgl2")` 只会拿到已有的那个，不会新建。
 */
function glReleaser(root: HTMLElement, before: Set<HTMLCanvasElement>): () => void {
  const lose: WEBGL_lose_context[] = [];
  for (const canvas of root.querySelectorAll("canvas")) {
    if (before.has(canvas)) continue;
    const extension = canvas.getContext("webgl2")?.getExtension("WEBGL_lose_context");
    if (extension) lose.push(extension);
  }
  return () => {
    for (const extension of lose) extension.loseContext();
  };
}

function atBottom(terminal: Terminal): boolean {
  const buffer = terminal.buffer.active;
  return buffer.viewportY >= buffer.baseY;
}

/** 一个 xterm 及其插件；属于某个会话（`owner`），会话结束后可以交给下一个会话。 */
class Engine {
  readonly terminal: Terminal;
  readonly fit = new FitAddon();
  renderer: "webgl" | "dom" = "dom";
  owner: Session | null = null;
  private readonly disposables: IDisposable[] = [];
  private webgl: WebglAddon | null = null;
  private releaseGl: () => void = () => {};
  private forgetAtlas: () => void = () => {};
  private readonly restoreNonce: () => void;

  constructor(host: HTMLElement, look: TermLook) {
    this.restoreNonce = patchStyleNonce();
    const platform = platformOf(navigator.platform);
    const mac = platform === "mac";
    const terminal = new Terminal({
      // `unicode.activeVersion` 是 proposed API，字素簇插件要用。
      allowProposedApi: true,
      convertEol: true,
      cursorBlink: false,
      scrollback: SCROLLBACK,
      // OSC 8 链接：不设时 xterm 先弹 confirm 再开；这里按 VS Code 的习惯 Ctrl/Cmd+单击直接开，
      // 只开 http / https（见 links.ts）。下划线和手形指针是 xterm 自带的悬停样式。
      linkHandler: {
        activate: (event, text) => activateLink(event, text, mac),
        hover: (event) => this.showLinkTitle(event),
        leave: () => this.hideLinkTitle(),
      },
      ...look.options,
    });
    this.terminal = terminal;
    terminal.loadAddon(this.fit);
    // 按 Unicode 15 的字素簇算宽度（插件加载时自己切到 `15-graphemes`）：中文、emoji 占的格数
    // 和终端里的程序算的一致。
    terminal.loadAddon(new UnicodeGraphemesAddon());
    // 普通文本里的 http(s) 地址（程序没用 OSC 8 包起来的，绝大多数是这种）：官方插件认出来、悬停加下划线，
    // 打开规则和 OSC 8 链接同一套（用户 2026-12-03：「终端里面的 URL 链接无法点击」）。
    terminal.loadAddon(
      new WebLinksAddon((event, uri) => activateLink(event, uri, mac), {
        hover: (event) => this.showLinkTitle(event),
        leave: () => this.hideLinkTitle(),
      }),
    );
    terminal.open(host);

    // 「有键盘输入」（预览标签据此转常驻，PLAN §4.26「预览标签」）：`onData` 里也有 xterm 替终端程序回
    // 的话（DA、光标位置、焦点报告），只有用户动作当场发出的那批才算，见 `../userInput.ts`。
    const typing = new InputWindow();
    this.disposables.push(
      terminal.onResize(() => this.owner?.publish()),
      terminal.onData((data) => {
        const frames = inputFrames(data);
        this.owner?.send(frames);
        // 真的发给了 hc 才算「有键盘输入」：Ctrl+\ 之类的快捷键被 `inputFrames` 滤掉，不算；回的话
        // 照发（程序在等），但不转常驻。
        if (frames.length > 0 && typing.take()) this.owner?.typed();
        // 用户提交了一行（回车）：`useLiveCwd` 据此在 150 ms 后读一次 `/cwd`（V3）。不装 integration 的终端
        // 也能在 `cd` 之后立刻纠正标题栏，不用等 2 秒轮询。
        if (data.includes("\r")) this.owner?.submit();
      }),
      terminal.onBinary((data) => this.owner?.send(binaryFrames(data))),
    );
    // 终端里程序的键盘模式（kitty 键盘协议、modifyOtherKeys），hc 原样转来，见 keyboard.ts。
    // 只记不拦（返回 false）：xterm 自己不处理这些序列。RIS（换终端时也写）回到默认。
    const keyboard = new KeyboardMode();
    this.disposables.push(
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
    );
    // 终端自己报的目录（V3）：OSC 633 `P;Cwd=` 与 OSC 7 `file://`。只读不吞（返回 false），
    // xterm 与终端里的程序看到的序列与没装处理器时一样。解析在 `../osc.ts`。
    this.disposables.push(
      terminal.parser.registerOscHandler(633, (data) => {
        const cwd = cwdFromOsc(633, data);
        if (cwd !== null) this.owner?.reportCwd(cwd);
        return false;
      }),
      terminal.parser.registerOscHandler(7, (data) => {
        const cwd = cwdFromOsc(7, data);
        if (cwd !== null) this.owner?.reportCwd(cwd);
        return false;
      }),
    );
    // 用户动作：按键走 `attachCustomKeyEventHandler`（xterm 在同一个事件里同步发数据）；粘贴与输入法上屏
    // 走捕获阶段，赶在 xterm 自己的处理器之前开窗。监听挂在 `terminal.element` 上，`attach` 搬家不影响。
    // 开多久看事件类型（`gestureSpan`）：输入法那几条 xterm 是延后一个定时器才发数据的。
    const gesture = (event: Event) => {
      const span = gestureSpan(event as KeyboardEvent);
      if (span !== null) typing.open(span);
    };
    const element = terminal.element;
    if (element !== undefined) {
      element.addEventListener("paste", gesture, true);
      element.addEventListener("input", gesture, true);
      element.addEventListener("compositionend", gesture, true);
      // 复制之后清掉选区（VS Code 同款，用户 2026-12-04）：xterm 的 copy 处理器在 `open()` 里登记、比这里早，
      // 它把选区写进 clipboardData 之后才轮到这一条，所以清掉不影响复制到的东西。原生 Ctrl+C、以及
      // `copySelection` 自己发的 copy 事件都走这里；右键菜单的复制不经过 copy 事件，选区留着。
      const forget = () => {
        if (terminal.hasSelection()) terminal.clearSelection();
      };
      element.addEventListener("copy", forget);
      this.disposables.push({
        dispose: () => {
          element.removeEventListener("paste", gesture, true);
          element.removeEventListener("input", gesture, true);
          element.removeEventListener("compositionend", gesture, true);
          element.removeEventListener("copy", forget);
        },
      });
    }
    terminal.attachCustomKeyEventHandler((event) => {
      // 复制粘贴跟着键盘所在的系统走（`../clipboardKeys.ts`，用户 2026-12-04）。认出来的键只返回 false，
      // 不 preventDefault：浏览器自己的 copy / paste 事件落到 xterm 的处理器上（选区进剪贴板、剪贴板内容按
      // 括号粘贴编码交给程序），不用剪贴板权限，桌面外壳里也能用。
      const clip = clipboardAction(event, platform, terminal.hasSelection());
      if (clip !== "send") {
        if (clip === "copy" && event.type === "keydown") this.copySelection();
        return false;
      }
      // keydown 与 keypress 都开：大写字母（Shift+字母、CapsLock）在 xterm 6 里从 keypress 发。
      gesture(event);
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
    this.useRenderer(look.gpu);
  }

  /**
   * 复制选区（Ctrl+Shift+C 这类浏览器没有原生加速键的组合）：在用户按键的同一个事件里调
   * `execCommand("copy")`，浏览器会发一次可信的 `copy` 事件，xterm 的处理器把选区写进 clipboardData——
   * 和原生 Ctrl+C 同一条路径，不需要剪贴板权限。`execCommand` 不可用时退回 `navigator.clipboard`
   * （右键菜单那条路径：桌面外壳里可能拿不到，失败时什么都不发生，选区还在）。
   */
  private copySelection(): void {
    const text = this.terminal.getSelection();
    if (text === "") return;
    try {
      if (document.execCommand("copy")) return;
    } catch {
      // 老浏览器已经不支持：退回剪贴板 API。
    }
    void copyText(text, systemClipboard());
  }

  /** 悬停在链接上：在指针处提示按住哪个键单击打开（链接画在画布里，没有元素可套 `Hint`）。 */
  private showLinkTitle(event: MouseEvent): void {
    const label = this.owner?.service.look.linkTitle ?? "";
    if (label !== "") pointerHints.show(label, pointRect(event.clientX, event.clientY));
  }

  private hideLinkTitle(): void {
    pointerHints.hide();
  }

  /**
   * 按设置用 WebGL 或 DOM（`terminal.gpu_acceleration`）。WebGL 要等 `open()` 之后（要有挂在文档里的元素）；
   * 拿不到上下文就记下失败，`auto` 时本页不再试。上下文丢了退回 DOM，下次变为可见时再试（`setVisible`）。
   */
  useRenderer(gpu: GpuAcceleration): void {
    if (!wantsGl(gpu, glFailed)) {
      this.dropGl();
      return;
    }
    if (this.webgl !== null) return;
    const root = this.terminal.element;
    if (root === undefined) return;
    try {
      const before = new Set(root.querySelectorAll("canvas"));
      const webgl = new WebglAddon();
      webgl.onContextLoss(() => {
        if (this.webgl === webgl) this.dropGl(true);
        else webgl.dispose();
      });
      // 图集合并后所有 WebGL 终端重传贴图（`glAtlas.ts`；上游修复 xtermjs/xterm.js#5883 之前的兜底）。
      webgl.onRemoveTextureAtlasCanvas(() => atlasWatch.atlasMerged());
      this.terminal.loadAddon(webgl);
      this.webgl = webgl;
      this.releaseGl = glReleaser(root, before);
      this.forgetAtlas = atlasWatch.add(this.terminal);
      this.setRenderer("webgl");
    } catch {
      glFailed = true;
      this.setRenderer("dom");
    }
  }

  /**
   * 卸下 WebGL（设置改成 DOM、上下文丢了）：xterm 自己换回 DOM 渲染。`lost`：上下文已经丢了，不用再
   * `loseContext`（对丢了的上下文再调只会报 GL 错误）。
   */
  private dropGl(lost = false): void {
    const webgl = this.webgl;
    if (webgl !== null) {
      this.webgl = null;
      this.forgetAtlas();
      this.forgetAtlas = () => {};
      webgl.dispose();
      if (!lost) this.releaseGl();
      this.releaseGl = () => {};
    }
    this.setRenderer("dom");
  }

  private setRenderer(renderer: "webgl" | "dom"): void {
    if (this.renderer === renderer) return;
    this.renderer = renderer;
    this.owner?.publish();
  }

  /** 把画面挂到 `host` 里（已经在里面就不动）。 */
  attach(host: HTMLElement): void {
    const element = this.terminal.element;
    if (element !== undefined && element.parentElement !== host) host.appendChild(element);
  }

  apply(options: ITerminalOptions): void {
    // 逐项比较再赋值：xterm 对每个改动的选项都会重排或重画。
    const current = this.terminal.options as Record<string, unknown>;
    for (const [key, value] of Object.entries(options)) {
      if (current[key] !== value) current[key] = value;
    }
  }

  dispose(): void {
    for (const disposable of this.disposables) disposable.dispose();
    this.webgl = null;
    this.forgetAtlas();
    this.terminal.dispose();
    this.releaseGl();
    this.restoreNonce();
  }
}

/** 一条到某个终端的实时连接。 */
interface Connection {
  link: TermLink;
  /** 最近一次告诉服务端的尺寸；一样的不重发。 */
  sent: Size | null;
  /**
   * 最近一次告诉 hc 的配色与格子尺寸（握手 query 或 display 帧，PLAN §4.23 第 8a 条）；一样的不重发。
   */
  display: Display | null;
  batcher: WriteBatcher;
  /** 把这条连接开头的整段重放包进一次同步输出（`ReplayHold`）。 */
  replay: ReplayHold;
  abort: AbortController;
  /** 还没画过这条连接的内容（屏上可能还是上一个终端的画面）。 */
  fresh: boolean;
  /** 已经换掉或结束：之后的事件都不理。 */
  done: boolean;
  blank: number | undefined;
  /** 握手成功的时刻（`performance.now()`）；握手没成功为 `null`。 */
  opened: number | null;
}

/** 要给服务端补回多少行：设置里的 `scrollback`，没给就用底（再按服务端上限收，见 `historyLines`）。 */
function scrollbackOf(look: TermLook): number {
  const lines = look.options.scrollback;
  return typeof lines === "number" ? lines : SCROLLBACK;
}

class Session {
  host: HTMLElement | null = null;
  private engine: Engine | null = null;
  private conn: Connection | null = null;
  private retry: RetryCount = NO_RETRIES;
  private retryTimer: number | undefined;
  /** 排好的下一次自动重连在什么时候（`performance.now()`）；没有排时为 `null`。 */
  private retryAt: number | null = null;
  /** 上一次开始握手的时刻：用户催着重连时两次至少隔 `NUDGE_MIN_GAP_MS`。 */
  private attemptAt = Number.NEGATIVE_INFINITY;
  private state: SessionState = INITIAL_STATE;
  private readonly listeners = new Set<(state: SessionState) => void>();
  private observer: ResizeObserver | null = null;
  private delay: number | undefined;
  private refitTimer: number | undefined;
  private visible = true;
  /** 最近一次用户用它的时刻（`touched`）：停放的终端按它淘汰（`liveBudget.ts`）。 */
  private lastActive = performance.now();
  private wantFocus = false;
  /** 这一轮第一次断开的时刻（`performance.now()`）；连着时为 `null`。「正在重新连接」从这里算满 1 秒才显示。 */
  private droppedAt: number | null = null;
  private noticeTimer: number | undefined;
  /** 终端已经结束（X1）：不再连，等工作区移除格子后 `release`。 */
  private ended = false;
  released = false;

  constructor(
    readonly address: string,
    readonly service: TermSessions,
    /** 所在格子（面板 id）：xterm 归格子。 */
    public slot: string,
  ) {}

  // ---- 给句柄用 ----

  mount(host: HTMLElement): void {
    if (this.released) return;
    this.host = host;
    this.observer?.disconnect();
    this.observer = new ResizeObserver(() => {
      window.clearTimeout(this.delay);
      this.delay = window.setTimeout(() => this.refitSoon(false), REFIT_DELAY_MS);
    });
    this.observer.observe(host);
    // 已淘汰（没有 xterm）、又挂在看不见的格子里：先不建，建了下一次 `balance` 也会把它淘汰；等
    // `setVisible(true)` 再建（那时 `host` 已经设好，那条路径量完尺寸就连）。
    if (!this.visible && this.engine === null) {
      this.service.occupy(this);
      this.service.balance();
      this.publish();
      return;
    }
    const engine = this.ensureEngine(host);
    this.service.occupy(this);
    engine.attach(host);
    this.service.balance();
    this.publish();
    this.refitSoon(false);
  }

  unmount(): void {
    this.observer?.disconnect();
    this.observer = null;
    window.clearTimeout(this.delay);
    window.clearTimeout(this.refitTimer);
    this.host = null;
  }

  setVisible(visible: boolean): void {
    if (this.released || visible === this.visible) return;
    this.visible = visible;
    // 看着它直到切走也算用过：刚切走的不会因为很久没按键就立刻满 TTL。
    this.touch(visible ? "shown" : "hidden");
    if (!visible) {
      this.drop();
      this.calm();
      // xterm 与 WebGL 不当场交还：新建的 WebGL 渲染要一帧之后才画得出东西，切回来时第一帧会是一块空白
      // （逐帧截图实测）。打开的终端多了、或者闲置满 TTL，才按最近活跃时刻淘汰（`TermSessions.balance`）。
      this.patch({ phase: "idle", notice: null });
      this.service.balance();
      return;
    }
    // 被淘汰过：新建 xterm，连接时握手带的 history 把画面和滚动历史补回来（PLAN §4.26 WB2）。
    if (this.host !== null) this.ensureEngine(this.host).attach(this.host);
    this.engine?.useRenderer(this.service.look.gpu);
    this.service.balance();
    this.retry = NO_RETRIES;
    this.patch({ phase: "connecting", notice: null });
    this.refitSoon(false);
  }

  /** 淘汰规则（`toEvict`）要的：拿着 xterm 没有、看不看得见、最近什么时候用过。已经 release 的不算打开着。 */
  liveEntry(): LiveEntry<Session> | null {
    if (this.released) return null;
    return { item: this, visible: this.visible, live: this.engine !== null, lastActive: this.lastActive };
  }

  /**
   * 淘汰（停放着、超了预算或闲置满 TTL）：销毁 xterm 与 WebGL。WS 停放时已经关了；会话、格子都留着，
   * 再次可见时 `setVisible(true)` 新建 xterm 重连。
   */
  evict(): void {
    if (this.released || this.visible || this.engine === null) return;
    this.drop();
    const engine = this.engine;
    this.engine = null;
    engine.dispose();
    this.publish();
  }

  focus(): void {
    this.wantFocus = true;
    this.touch("focus");
    if (this.conn !== null && this.conn.opened !== null) this.takeFocus();
    else this.nudge();
  }

  subscribe(listener: (state: SessionState) => void): () => void {
    this.listeners.add(listener);
    listener(this.state);
    return () => this.listeners.delete(listener);
  }

  hasSelection(): boolean {
    return this.engine?.terminal.hasSelection() ?? false;
  }

  selection(): string {
    return this.engine?.terminal.getSelection() ?? "";
  }

  selectAll(): void {
    const engine = this.engine;
    if (engine === null) return;
    engine.terminal.selectAll();
    engine.terminal.focus();
  }

  clear(): void {
    const engine = this.engine;
    if (engine === null) return;
    // `clear()` 只清 xterm 的画面与回滚内容；`reset()` 与写 `\x0c` 都会让终端里的程序清屏，这里不要。
    engine.terminal.clear();
    engine.terminal.focus();
  }

  paste(data: string): void {
    const engine = this.engine;
    if (engine === null) return;
    // `paste()` 走 xterm 自己的粘贴路径（括号粘贴模式、换行转换），和浏览器里的 Ctrl+V 一样。
    engine.terminal.paste(data);
    engine.terminal.focus();
  }

  reconnect(): void {
    if (this.released || this.ended) return;
    this.drop();
    this.calm();
    this.retry = NO_RETRIES;
    this.patch({ phase: "connecting", notice: null });
    this.refitSoon(false);
  }

  release(): void {
    if (this.released) return;
    this.released = true;
    this.drop();
    this.calm();
    this.unmount();
    this.listeners.clear();
    const engine = this.engine;
    this.engine = null;
    // 还拿着 xterm（没被同一格子的新会话接手）：销毁并交还 WebGL 上下文。
    engine?.dispose();
    this.service.forget(this);
  }

  /** 工作区要它聚焦（等着拿焦点）：排队握手时排在前面。 */
  get eager(): boolean {
    return this.wantFocus;
  }

  /** 轮到它握手了：量一次尺寸就连（没挂载、停放着、已结束时什么都不做，闸门交给下一个）。 */
  resume(): void {
    this.refit(false);
  }

  /** 同一格子的新会话要接手 xterm：断开自己的连接，把引擎交出去。 */
  giveUpEngine(): Engine | null {
    const engine = this.engine;
    if (engine === null) return null;
    this.drop();
    this.unmount();
    this.engine = null;
    engine.owner = null;
    return engine;
  }

  // ---- 给引擎和服务用 ----

  /** 推一次最新状态（渲染器、行列可能变了）。 */
  publish(): void {
    const terminal = this.engine?.terminal;
    this.patch({
      renderer: this.engine?.renderer ?? null,
      grid: terminal === undefined ? null : { cols: terminal.cols, rows: terminal.rows },
    });
  }

  send(frames: Uint8Array<ArrayBuffer>[]): void {
    const conn = this.conn;
    if (conn === null || !conn.link.open) {
      // 断开时按的键发不出去；但用户在这里按键说明想用它：别等退避，现在就连。
      this.nudge();
      return;
    }
    for (const frame of frames) conn.link.sendBinary(frame);
  }

  /** 用户提交了一行（回车）：告诉订阅者，`useLiveCwd` 会在去抖之后读一次 `/cwd`。 */
  submit(): void {
    this.service.submitted(this);
  }

  /** 有一个按键真的发给了 hc（预览标签转常驻，见 `onTyped`）。 */
  typed(): void {
    this.touch("input");
    this.service.typed(this);
  }

  /** 终端自己报了目录（OSC 633 / OSC 7）：标题栏当场换，不用等轮询。 */
  reportCwd(cwd: string): void {
    this.service.reportCwd(this, cwd);
  }

  /** 外观或渲染器设置变了：套上去，下一帧重新量（xterm 换字体、换渲染器后格子尺寸会变）。 */
  restyle(options: ITerminalOptions, gpu: GpuAcceleration): void {
    this.engine?.apply(options);
    this.engine?.useRenderer(gpu);
    this.refitSoon(false);
  }

  /**
   * 下一轮任务里重新量并排版。用 `setTimeout` 而不是 `requestAnimationFrame`：xterm 的重画本身排在下一帧的
   * rAF 里（`RenderService` 的 `RenderDebouncer`），resize 会先清空画布（WebGL 还要重建字形图集）；如果这次
   * resize 也在 rAF 回调里（原来是 `requestAnimationFrame(() => this.refit(again))`），重画就落到再下一帧，
   * 收起 / 展开左栏时会看到一帧空白（2026-12-08 逐帧截图实测）。放进普通任务后，xterm 排的重画与这次 resize
   * 在同一帧提交（VS Code 的 `TerminalResizeDebouncer` 同样用计时器 / 空闲回调，不用 rAF）。
   * `again`：尺寸没变也再告诉服务端一遍（见 `TermSessions` 的 `reclaim`）。
   */
  refitSoon(again: boolean): void {
    window.clearTimeout(this.refitTimer);
    this.refitTimer = window.setTimeout(() => this.refit(again), 0);
  }

  // ---- 内部 ----

  private touch(event: Touch): void {
    this.lastActive = touched(this.lastActive, event, performance.now());
  }

  /** 这个会话的 xterm：没有就从格子里接手上一个会话的，再没有就新建在 `host` 里。 */
  private ensureEngine(host: HTMLElement): Engine {
    if (this.engine === null) {
      this.engine = this.service.takeFromSlot(this) ?? new Engine(host, this.service.look);
      this.engine.owner = this;
    }
    return this.engine;
  }

  private patch(change: Partial<SessionState>): void {
    const next = { ...this.state, ...change };
    if (
      next.phase === this.state.phase &&
      next.notice === this.state.notice &&
      next.renderer === this.state.renderer &&
      sameSize(next.grid, this.state.grid)
    ) {
      return;
    }
    this.state = next;
    for (const listener of this.listeners) listener(next);
  }

  private takeFocus(): void {
    this.wantFocus = false;
    // 刚点过的实例按钮也让出焦点；只有页面别处的输入框正在用时不抢。键盘在左栏行走时也不抢：终端里的
    // Tab 是 0x09，焦点进去就出不来（复审 2-2），而这里发生在 WS 接上时，比 `App` 把焦点放回行的 effect 晚。
    const hold = { typingElsewhere: typingElsewhere(this.host), onSidebarRow: onSidebarRow(this.host) };
    if (this.engine !== null && mayTakeFocus(hold)) this.engine.terminal.focus();
  }

  private apply(size: Size): void {
    const terminal = this.engine?.terminal;
    if (terminal === undefined || (terminal.cols === size.cols && terminal.rows === size.rows)) return;
    const pinned = atBottom(terminal);
    terminal.resize(size.cols, size.rows);
    if (pinned) terminal.scrollToBottom();
  }

  /**
   * 终端此刻的配色与格子尺寸（`display.ts`）：颜色取 xterm 现在用的主题；格子取 xterm 实际排版的尺寸——`.xterm-screen`
   * 按格子大小 × 行列排版（WebGL 与 DOM 渲染都是），除以行列就是一格的 CSS 像素。还没排版时只报颜色。
   */
  private currentDisplay(): Display {
    const terminal = this.engine?.terminal;
    if (terminal === undefined) return {};
    const screen = terminal.element?.querySelector(".xterm-screen");
    const rect = screen?.getBoundingClientRect();
    const cell =
      rect === undefined || rect.width <= 0 || rect.height <= 0
        ? null
        : { width: rect.width / terminal.cols, height: rect.height / terminal.rows };
    return displayOf(terminal.options.theme ?? {}, cell, window.devicePixelRatio);
  }

  /**
   * 告诉服务端：配色 / 格子变了先发 display、再发尺寸（字号变了时程序被 SIGWINCH 叫醒去问格子大小，问到的已经是新的，
   * `refitFrames`）。`again`：尺寸没变也再说一遍（见 `TermSessions` 的 `reclaim`）。
   */
  private report(size: Size, again: boolean): void {
    const conn = this.conn;
    if (conn === null || !conn.link.open) return;
    const display = this.currentDisplay();
    const frames = refitFrames({ display: conn.display, size: conn.sent }, { display, size }, again);
    if (frames.length === 0) return;
    for (const frame of frames) conn.link.sendText(frame);
    conn.display = display;
    conn.sent = size;
  }

  /** 量挂载点 → 本地排版 → 告诉服务端（还没连上就带着这个尺寸去连）。 */
  private refit(again: boolean): void {
    if (this.released || this.ended || this.engine === null || this.host === null || !this.visible) return;
    const size = clampSize(this.engine.fit.proposeDimensions());
    // 挂载点还没排版（隐藏、宽高为 0）时量不出数，等 ResizeObserver 再叫。
    if (size === null) return;
    this.apply(size);
    if (this.conn !== null) this.report(size, again);
    else this.connect(size);
  }

  /** 丢掉当前连接（新连接的第一批字节到了才换掉现在的画面）。 */
  private drop(): void {
    window.clearTimeout(this.retryTimer);
    this.retryAt = null;
    this.service.handshakeDone(this);
    const conn = this.conn;
    if (conn === null) return;
    conn.done = true;
    conn.abort.abort();
    window.clearTimeout(conn.blank);
    conn.link.close();
    conn.batcher.dispose();
    // 重放到一半断了：把同步输出关掉，不让画面一直停在切换之前（xterm 自己 1 秒后也会放手）。
    conn.replay.finish();
    this.conn = null;
  }

  /** 用户聚焦或按键：正在等退避的话，跳过剩下的等待立刻重连一次（`nudgeNow`）。 */
  private nudge(): void {
    if (this.released || this.ended || !this.visible) return;
    const now = performance.now();
    const waiting = this.retryAt === null ? null : this.retryAt - now;
    if (!nudgeNow(waiting, now - this.attemptAt)) return;
    this.drop();
    this.refitSoon(false);
  }

  /** 不再等着显示「正在重新连接」：连上了、停放、结束、手动重连。 */
  private calm(): void {
    window.clearTimeout(this.noticeTimer);
    this.droppedAt = null;
  }

  /** 显示一条提示；自动重连中的「实时画面断开了」等断开满 1 秒再显示（X5），这期间连上了就不显示。 */
  private show(notice: Notice): void {
    window.clearTimeout(this.noticeTimer);
    const since = this.droppedAt === null ? Number.POSITIVE_INFINITY : performance.now() - this.droppedAt;
    const wait = noticeDelayMs(notice, since);
    if (wait === 0) {
      this.patch({ notice });
      return;
    }
    this.noticeTimer = window.setTimeout(() => {
      if (!this.released && !this.ended && this.state.phase !== "live") this.patch({ notice });
    }, wait);
  }

  /** 终端结束了：断开、不再重连，告诉订阅者（工作区移除格子，非零退出码时弹提示）。 */
  private end(exitCode: number | null): void {
    if (this.released || this.ended) return;
    this.ended = true;
    this.drop();
    this.calm();
    this.patch({ phase: "idle", notice: null });
    this.service.ended(this, exitCode);
  }

  /** 清掉上一个终端留下的画面（还没清过时）。 */
  private clearStale(conn: Connection): void {
    if (!conn.fresh) return;
    conn.fresh = false;
    this.engine?.terminal.write(RESET);
  }

  private connect(size: Size): void {
    const terminal = this.engine?.terminal;
    if (terminal === undefined) return;
    // 一次只握手一个（§4.26 失败模式「同时恢复多个面板」）：轮不到就排队，上一个 open 或失败后再连。
    if (!this.service.claimHandshake(this)) return;
    this.attemptAt = performance.now();
    // 握手时就带上配色与格子尺寸：attach 一开始 hc 就按它们回答程序的查询（OSC 10 / 11 / 12、`CSI 16 t`）。
    const display = this.currentDisplay();
    const conn: Connection = {
      // 下面 `openLink` 返回后立刻换上；回调不会在那之前来（`link.ts` 的约定）。
      link: CLOSED_LINK,
      sent: size,
      display,
      batcher: new WriteBatcher((data) => {
        // 写进 xterm 之后才报告流控（§4.31.1 `term_ack`）：背压跟着画面真正消化的速度走。
        const ack = () => conn.link.ack(data.length);
        if (conn.fresh) {
          conn.fresh = false;
          window.clearTimeout(conn.blank);
        }
        conn.replay.push(data, ack);
      }, timers),
      replay: new ReplayHold(
        (data, done) => terminal.write(data, done),
        timers,
        () => performance.now(),
        () => conn.batcher.flush(),
      ),
      abort: new AbortController(),
      fresh: true,
      done: false,
      blank: undefined,
      opened: null,
    };
    this.conn = conn;
    // 要补回的历史行数：用户设的行数，但服务端只存得住 `MAX_HISTORY` 行（`term/size.ts` 的 `historyLines`）。
    conn.link = openLink(streamPath(this.address, size, historyLines(scrollbackOf(this.service.look)), displayParams(display)), {
      open: () => {
        this.service.handshakeDone(this);
        if (conn.done) return;
        conn.opened = performance.now();
        this.retry = { ...this.retry, offline: 0 };
        // 接上了（含重连）：attach 的重绘不重放 OSC，`useLiveCwd` 要让焦点那一格立刻重读 `/cwd`（V3）。
        this.service.attached(this);
        // 恢复了：提示自动消失，还没显示的也不显示了。
        this.calm();
        this.patch({ phase: "live", notice: null });
        // 终端里一直没有输出时，不能一直挂着上一个终端的画面。
        conn.blank = window.setTimeout(() => this.clearStale(conn), STALE_PICTURE_MS);
        if (this.wantFocus) this.takeFocus();
        // 握手期间面板可能又变了。
        this.refit(false);
      },
      text: (text) => {
        if (conn.done) return;
        // 第一帧是 hc 实际给的尺寸：正常就是握手时要的那个，不一样时以它为准。
        const actual = parseSize(text);
        if (actual !== null && !sameSize(actual, conn.sent)) this.apply(actual);
      },
      data: (bytes) => {
        if (conn.done) return;
        conn.replay.arrived();
        conn.batcher.push(bytes);
      },
      close: (code, reason) => {
        this.service.handshakeDone(this);
        if (conn.done) return;
        // 服务端已经知道终端结束了（4000）：不用再读画面、重连一次才知道。
        const exit = exitOf(code, reason);
        if (exit !== null) {
          this.end(exit.exitCode);
          return;
        }
        this.droppedAt ??= performance.now();
        this.patch({ phase: "idle" });
        conn.batcher.flush();
        conn.replay.finish();
        window.clearTimeout(conn.blank);
        this.clearStale(conn);
        this.diagnose(conn);
      },
    });
  }

  /** 连接断了或握手没成：读一次 `/screen` 判断原因，决定提示和要不要重连（`afterDrop`）。 */
  private diagnose(conn: Connection): void {
    const lived = conn.opened === null ? null : performance.now() - conn.opened;
    // 画面本身不用（不再换成快照，断线时留着刚才的实时画面）；读不读得到决定是哪一种断开。
    const decide = (probe: Probe) => {
      if (conn.done) return;
      const next = afterDrop(lived, probe, this.retry);
      // hc 说这个地址不存在了（`/screen` 404）：确认过的终点，结束会话（格子由工作区移除，不知道退出码）。
      if (next.end) {
        this.end(null);
        return;
      }
      this.retry = next.retry;
      this.show(next.notice);
      if (next.reconnectMs === null) return;
      window.clearTimeout(this.retryTimer);
      this.retryAt = performance.now() + next.reconnectMs;
      this.retryTimer = window.setTimeout(() => {
        this.retryAt = null;
        if (this.released || this.conn !== conn) return;
        this.drop();
        this.refitSoon(false);
      }, next.reconnectMs);
    };
    api.terminal.screen(this.address, conn.abort.signal).then(
      () => decide({ kind: "screen" }),
      (err: unknown) =>
        decide(
          err instanceof NetworkError
            ? { kind: "network" }
            : err instanceof HttpError && err.status === 404
              ? { kind: "missing" }
              : { kind: "error", err },
        ),
    );
  }
}

/** 会话服务。全应用一个（`termSessions`）。 */
export class TermSessions {
  look: TermLook = { options: {}, gpu: "auto", linkTitle: "" };
  private readonly sessions = new Map<string, Session>();
  /** 格子 → 现在拿着这个格子 xterm 的会话。 */
  private readonly slots = new Map<string, Session>();
  /** 握手闸门：一次一个、聚焦的先放、卡住 3 秒就放下一个（`gate.ts`）。 */
  private readonly gate = new HandshakeGate<Session>(
    (session) => session.resume(),
    (session) => session.eager,
    (session) => session.released,
    { set: (callback, ms) => window.setTimeout(callback, ms), clear: (handle) => window.clearTimeout(handle) },
  );
  private watching = false;
  /** 下一次按 TTL 再判淘汰的定时器（`balance`）。 */
  private recheck: number | undefined;
  /** 地址 → 「这个终端结束了」的订阅者（`onEnded`）。 */
  private readonly endListeners = new Map<string, Set<(exitCode: number | null) => void>>();
  /** 地址 → 「用户提交了一行」的订阅者（`onSubmitted`，V3）。 */
  private readonly submitListeners = new Map<string, Set<() => void>>();
  /** 地址 → 「有按键发给了 hc」的订阅者（`onTyped`，预览标签）。 */
  private readonly typedListeners = new Map<string, Set<() => void>>();
  /** 地址 → 「终端报了自己的目录」的订阅者（`onCwd`，V3）。 */
  private readonly cwdListeners = new Map<string, Set<(cwd: string) => void>>();
  /** 地址 → 「接上了（含重连）」的订阅者（`onAttached`，V3）。 */
  private readonly attachListeners = new Map<string, Set<() => void>>();

  /**
   * 打开（或拿到已开着的）某个地址的会话。同一个地址在网页里只开一次（PLAN §4.26「内容唯一」）。
   * `slot` 是放它的面板 id：xterm 归格子，见文件头。
   */
  open(address: string, options: { slot: string }): TermHandle {
    let session = this.sessions.get(address);
    if (session === undefined) {
      session = new Session(address, this, options.slot);
      this.sessions.set(address, session);
      this.watch();
    } else {
      moveSlot(this.slots, session, options.slot);
    }
    const s = session;
    return {
      address,
      mount: (host) => s.mount(host),
      unmount: () => s.unmount(),
      setVisible: (visible) => s.setVisible(visible),
      focus: () => s.focus(),
      subscribe: (listener) => s.subscribe(listener),
      reconnect: () => s.reconnect(),
      hasSelection: () => s.hasSelection(),
      selection: () => s.selection(),
      selectAll: () => s.selectAll(),
      clear: () => s.clear(),
      paste: (data) => s.paste(data),
    };
  }

  /** 结束某个地址的会话：关 WS，xterm 没被接手就销毁（工作区在内容离开模型时调，经 `PaneKind.dispose`）。 */
  release(address: string): void {
    this.sessions.get(address)?.release();
  }

  /**
   * 订阅某个地址的终端结束（X1：程序自己退出、别处 `hc kill`）。`exitCode` 来自关闭码 4000 的 reason，
   * 不知道时为 `null`。返回退订函数。会话被工作区 `release` 之后不再通知（那是关闭，不是退出）。
   */
  onEnded(address: string, listener: (exitCode: number | null) => void): () => void {
    let listeners = this.endListeners.get(address);
    if (listeners === undefined) {
      listeners = new Set();
      this.endListeners.set(address, listeners);
    }
    listeners.add(listener);
    return () => {
      const current = this.endListeners.get(address);
      current?.delete(listener);
      if (current?.size === 0) this.endListeners.delete(address);
    };
  }

  /**
   * 订阅某个地址「有按键发给了 hc」（预览标签转常驻，用户 2026-12-02）：快捷键、Ctrl+\ 不算。
   * 返回退订函数。会话被 `release` 之后不再通知。
   */
  onTyped(address: string, listener: () => void): () => void {
    let listeners = this.typedListeners.get(address);
    if (listeners === undefined) {
      listeners = new Set();
      this.typedListeners.set(address, listeners);
    }
    listeners.add(listener);
    return () => {
      const current = this.typedListeners.get(address);
      current?.delete(listener);
      if (current?.size === 0) this.typedListeners.delete(address);
    };
  }

  /**
   * 订阅某个地址「用户提交了一行」（回车，V3）：`useLiveCwd` 据此在 150 ms 后读一次 `/cwd`。
   * 返回退订函数。会话被 `release` 之后不再通知。
   */
  onSubmitted(address: string, listener: () => void): () => void {
    let listeners = this.submitListeners.get(address);
    if (listeners === undefined) {
      listeners = new Set();
      this.submitListeners.set(address, listeners);
    }
    listeners.add(listener);
    return () => {
      const current = this.submitListeners.get(address);
      current?.delete(listener);
      if (current?.size === 0) this.submitListeners.delete(address);
    };
  }

  /**
   * 订阅某个地址「终端自己报了目录」（OSC 633 / OSC 7，V3）：标题栏当场换。
   * 返回退订函数。会话被 `release` 之后不再通知。
   */
  onCwd(address: string, listener: (cwd: string) => void): () => void {
    let listeners = this.cwdListeners.get(address);
    if (listeners === undefined) {
      listeners = new Set();
      this.cwdListeners.set(address, listeners);
    }
    listeners.add(listener);
    return () => {
      const current = this.cwdListeners.get(address);
      current?.delete(listener);
      if (current?.size === 0) this.cwdListeners.delete(address);
    };
  }

  /**
   * 订阅某个地址「接上了」（首次握手或重连成功，V3）：`useLiveCwd` 用它让焦点那一格立刻重读 `/cwd`，
   * 因为 attach 的重绘不会再报一次 OSC。返回退订函数。
   */
  onAttached(address: string, listener: () => void): () => void {
    let listeners = this.attachListeners.get(address);
    if (listeners === undefined) {
      listeners = new Set();
      this.attachListeners.set(address, listeners);
    }
    listeners.add(listener);
    return () => {
      const current = this.attachListeners.get(address);
      current?.delete(listener);
      if (current?.size === 0) this.attachListeners.delete(address);
    };
  }

  /** 会话接上了（`Session.connect` 的 open 回调）。 */
  attached(session: Session): void {
    if (this.sessions.get(session.address) !== session) return;
    for (const listener of [...(this.attachListeners.get(session.address) ?? [])]) listener();
  }

  /** 会话里用户按了回车（`Session.submit`）。 */
  typed(session: Session): void {
    if (this.sessions.get(session.address) !== session) return;
    for (const listener of [...(this.typedListeners.get(session.address) ?? [])]) listener();
  }

  submitted(session: Session): void {
    if (this.sessions.get(session.address) !== session) return;
    for (const listener of [...(this.submitListeners.get(session.address) ?? [])]) listener();
  }

  /** 会话里终端报了自己的目录（`Session.reportCwd`）。 */
  reportCwd(session: Session, cwd: string): void {
    if (this.sessions.get(session.address) !== session) return;
    for (const listener of [...(this.cwdListeners.get(session.address) ?? [])]) listener(cwd);
  }

  /** 会话发现终端结束了。 */
  ended(session: Session, exitCode: number | null): void {
    if (this.sessions.get(session.address) !== session) return;
    for (const listener of [...(this.endListeners.get(session.address) ?? [])]) listener(exitCode);
  }

  /** 终端设置或配色变了：套到所有开着的终端上，重新量行列。 */
  configure(look: TermLook): void {
    const changed = JSON.stringify(look.options) !== JSON.stringify(this.look.options);
    const gpu = look.gpu !== this.look.gpu;
    this.look = look;
    // 设置改了就重新判断（VS Code 改 `gpuAcceleration` 时也清掉「WebGL 失败过」）。
    if (gpu) glFailed = false;
    if (!changed && !gpu) return;
    for (const session of this.sessions.values()) session.restyle(look.options, look.gpu);
  }

  /**
   * 外壳说 serve 重启好了（§4.31.1 `backend-restarted`）：旧的流都已经以 1012 结束，各会话不用等退避，
   * 现在就重连（握手照样经闸门一次一个）。
   */
  backendRestarted(): void {
    for (const session of this.sessions.values()) session.reconnect();
  }

  /**
   * 停放的终端按活跃度淘汰（`toEvict`：n ≤ 3 不动、活终端最多 `LIVE_BUDGET` 个、闲置满 TTL 的淘汰到剩 3 个、
   * 看得见的不动）。打开、挂载、可见性变化、会话结束时调；还有要等 TTL 的，排一个定时器到那一刻，不轮询。
   */
  balance(): void {
    window.clearTimeout(this.recheck);
    this.recheck = undefined;
    const entries = [...this.sessions.values()].flatMap((session) => session.liveEntry() ?? []);
    const now = performance.now();
    const plan = toEvict(entries, now);
    for (const session of plan.evict) session.evict();
    if (plan.recheckAt !== null) {
      this.recheck = window.setTimeout(() => this.balance(), Math.max(0, plan.recheckAt - now));
    }
  }

  /** 这个格子里另一个会话的 xterm（要被接手了）；格子是空的或就是自己时为 `null`。 */
  takeFromSlot(session: Session): Engine | null {
    const holder = donorFor(this.slots, session);
    if (holder === null) return null;
    const engine = holder.giveUpEngine();
    engine?.apply(this.look.options);
    return engine;
  }

  occupy(session: Session): void {
    occupy(this.slots, session);
  }

  forget(session: Session): void {
    if (this.sessions.get(session.address) === session) this.sessions.delete(session.address);
    // 订阅不按地址清：同一个地址关掉再开是两次提交，另一个面板可能已经为新会话登记了监听，
    // 清表会把它们一起删掉。退订函数自己会清（`onEnded` 一直就是这么做的）。
    vacate(this.slots, session);
    this.gate.forget(session);
    this.balance();
  }

  /** 握手前拿闸门（§4.26 失败模式「同时恢复多个面板」）；拿不到就排队，轮到时 `resume`。 */
  claimHandshake(session: Session): boolean {
    return this.gate.claim(session);
  }

  /** 握手有结果了（open、失败、被丢掉）：闸门交给下一个。 */
  handshakeDone(session: Session): void {
    this.gate.done(session);
  }

  /**
   * 同一个终端别人也在看时（herdr 窗口、另一个浏览器标签页），最后发尺寸的说了算，而且 hc 不通知
   * 其它观看者。回到这一页时把自己的尺寸再说一遍，画面才和这里的行列对得上。监听只挂一份。
   */
  private watch(): void {
    if (this.watching) return;
    this.watching = true;
    const reclaim = () => {
      if (document.visibilityState !== "visible") return;
      for (const session of this.sessions.values()) session.refitSoon(true);
    };
    window.addEventListener("focus", reclaim);
    document.addEventListener("visibilitychange", reclaim);
    this.watchPixelRatio();
  }

  /**
   * `devicePixelRatio` 变了（换显示器、系统缩放、浏览器整页缩放）：格子的设备像素跟着变，重新量一遍、告诉 hc
   * （PLAN §4.26「C 终端配色告诉 hc」）。`matchMedia` 只盯当前这个比例，变了以后换成新的比例再盯。
   */
  private watchPixelRatio(): void {
    const query = window.matchMedia(`(resolution: ${window.devicePixelRatio}dppx)`);
    query.addEventListener(
      "change",
      () => {
        for (const session of this.sessions.values()) session.refitSoon(false);
        this.watchPixelRatio();
      },
      { once: true },
    );
  }
}

export const termSessions = new TermSessions();
