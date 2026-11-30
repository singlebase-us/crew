// 面板内容的注册表（PLAN §4.26）：工作区只认这里的接口，不认具体页面。具体页面由 `panes/` 注册进来
// （那是唯一同时 import 本文件与具体页面的地方）。这里只有类型和一个 Map；只 import `model/`。

import type { ReactNode } from "react";
import { type Content, type ContentKind, contentKey, type OpenIntent, placementOf } from "./model/sheets.ts";

/** 工作区交给内容的命令（全局按键算出来的、要由当前内容处理的那几个）。 */
export type PaneCommand =
  /** Ctrl/⌘+S：员工页保存文档；终端不处理。 */
  | { kind: "save" }
  /** 没被别处处理的 Esc：协作图退出铺满。 */
  | { kind: "escape" };

/** 面板标题栏要显示的东西（WK2 起才有标题栏）。 */
export interface PaneTitle {
  name: string;
  cwd: string | null;
}

/** 工作区交给内容的全部能力。 */
export interface PaneEnv {
  /** 这个面板是工作区里聚焦的那个：终端只在这时拿焦点。 */
  focused: boolean;
  /** 所在标签页是当前标签页。 */
  visible: boolean;
  /** 打开别的内容（左栏、协作图节点都发意图）。 */
  open(intent: OpenIntent): void;
  closeSelf(): void;
  setTitle(title: PaneTitle): void;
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

export function paneCanClose(content: Content): Promise<boolean> {
  return kindFor(content).canClose?.(content) ?? Promise.resolve(true);
}
