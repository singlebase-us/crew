// 面板内容的注册表（PLAN §4.26）：工作区只认这里的接口，不认具体页面。具体页面由 `panes/` 注册进来
// （那是唯一同时 import 本文件与具体页面的地方）。这里只有类型和一个 Map；只 import `model/`。

import type { ReactNode } from "react";
import { type Content, type ContentKind, contentKey, type OpenIntent, placementOf } from "./model/sheets.ts";

/**
 * 状态图标的名字，和 `widgets/statusGlyph.tsx` 的 `StatusName` 是同一个集合。这里再写一遍是因为本文件
 * 只许 import `model/`（PLAN §4.26），`widgets/` 进不来；改那边要一起改。
 */
export type PaneStatus = "working" | "idle" | "blocked" | "done" | "unknown" | "starting" | "waiting";

/** 工作区交给内容的命令（全局按键算出来的、要由当前内容处理的那几个）。 */
export type PaneCommand =
  /** Ctrl/⌘+S：员工页保存文档；终端不处理。 */
  | { kind: "save" }
  /** 没被别处处理的 Esc：协作图退出铺满。 */
  | { kind: "escape" };

/**
 * 面板标题栏要显示的东西（WK2 起每个分屏面板都有标题栏）。由内容算好交出来：工作区的视图不 import
 * `shell/`（状态图标）也不认识 shell，所以这里放的是画出来的样子，不是原始数据。
 */
export interface PaneTitle {
  /** 主名（DESIGN 第 24 条：title 为主名、实例名区分）；地址不显示（用户 2026-12-09：内部信息不做悬停提示）。 */
  name: string;
  cwd: string | null;
  /** 状态图标（同左栏 `statusIconFor`，含「启动中」）：图标名、`.st.<cls>` 颜色类、已翻译的文字；没有状态时为 `null`。 */
  status: { name: PaneStatus; cls: "w" | "i" | "b" | "d" | "s"; label: string } | null;
  /** 网页新开的 shell：名字前加「shell」标签（WK4 起才会为真）。 */
  shell: boolean;
  /**
   * 关闭这一格的后果，由内容决定、视图只管画（架构评审 A5：工作区不认识 shell）：`detach` 只断开查看
   * （「×」），`end` 连终端一起结束（电源图标，网页新开的 shell，WK4）。写进按钮的 `data-closes`。
   */
  closes: "detach" | "end";
}

/**
 * 内容自己往标题栏右键菜单里加的项（终端：「退出」）。只有结构，不引 `widgets/` 的菜单类型：视图把它们
 * 和自己的项（分屏打开协作图、关闭面板）拼成一个菜单。`label` 是 `t()` 的英文原句（已在词典里）。
 */
export interface PaneAction {
  id: string;
  label: string;
  danger?: boolean;
  run(): void;
}

/** 工作区交给内容的全部能力。 */
export interface PaneEnv {
  /** 面板 id（叶子 id）。在整个工作区唯一、换内容时不变：终端会话按它把 xterm 留在这个格子里。 */
  paneId: string;
  /** 这个面板是工作区里聚焦的那个：终端只在这时拿焦点。 */
  focused: boolean;
  /** 所在标签页是当前标签页。为假时内容应当停放（终端：关 WS、交还 WebGL，保留画面）。 */
  visible: boolean;
  /** 打开别的内容（左栏、协作图节点都发意图）。 */
  open(intent: OpenIntent): void;
  closeSelf(): void;
  setTitle(title: PaneTitle): void;
  /** 标题栏右键菜单里内容自己的项（终端：「退出」）；和标题一样由内容交出来，视图打开菜单时读。 */
  setActions(actions: readonly PaneAction[]): void;
  /**
   * 用户动过这一页，把它从预览标签转成常驻（VS Code 的 `enablePreview`，用户 2026-12-02）：终端在真的发键给
   * hc 时、内容里有输入/改动时调。已经不是预览就当没发生（模型里 `commitPreview` 保证）。
   */
  commitPreview(): void;
}

type Of<K extends ContentKind> = Extract<Content, { kind: K }>;

export interface PaneKind<K extends ContentKind> {
  kind: K;
  /** `pane`：进分屏树；`sheet`：整页单例。 */
  placement: "pane" | "sheet";
  key(content: Of<K>): string;
  render(content: Of<K>, env: PaneEnv): ReactNode;
  /** 全局命令；返回是否处理了。 */
  command?(command: PaneCommand, content: Of<K>): boolean;
  /** 关闭前确认（员工页：未保存检查）。 */
  canClose?(content: Of<K>): Promise<boolean>;
  /**
   * 内容从工作区模型里消失了（面板关了、被别的内容换掉、所在标签页关了）：结束它占的资源。由工作区按
   * 模型差异调用（`removedContents`），不跟 React 的卸载走——面板移动、标签页停放时组件会卸载再挂载，
   * 那不是结束。终端：结束会话、关 WS。
   */
  dispose?(content: Of<K>): void;
}

type AnyPaneKind = { [K in ContentKind]: PaneKind<K> }[ContentKind];

const kinds = new Map<ContentKind, AnyPaneKind>();

/** 登记一种内容。同一种登记两次以后一次为准（开发时热更新会再跑一遍 `panes/index.ts`）。 */
export function registerPane<K extends ContentKind>(kind: PaneKind<K>): void {
  if (kind.placement !== placementOf(kind.kind)) {
    throw new Error(`pane kind ${kind.kind}: placement ${kind.placement} does not match the workspace model`);
  }
  kinds.set(kind.kind, kind as AnyPaneKind);
}

/**
 * 取某个内容对应的注册项。登记时按 `kind.kind` 存，所以取出来的项一定接受这种内容：这里收窄一次类型，
 * 调用方就不用对每种内容各写一遍。
 */
function kindFor(content: Content): PaneKind<ContentKind> {
  const kind = kinds.get(content.kind);
  if (kind === undefined) throw new Error(`no pane kind registered for ${contentKey(content)}`);
  return kind as unknown as PaneKind<ContentKind>;
}

export function renderPane(content: Content, env: PaneEnv): ReactNode {
  return kindFor(content).render(content, env);
}

export function paneCommand(content: Content, command: PaneCommand): boolean {
  return kindFor(content).command?.(command, content) ?? false;
}

export function paneDispose(content: Content): void {
  kindFor(content).dispose?.(content);
}

export function paneCanClose(content: Content): Promise<boolean> {
  return kindFor(content).canClose?.(content) ?? Promise.resolve(true);
}
