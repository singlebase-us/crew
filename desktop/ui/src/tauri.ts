// 选择页与外壳之间的唯一入口：三个命令、它们的参数与回复的 TypeScript 形状。
//
// 不引 `@tauri-apps/api`：页面只调三个命令，`withGlobalTauri`（tauri.conf.json）已经把
// `window.__TAURI__.core.invoke` 放在全局，为一个薄封装加一个 npm 依赖不划算（AGENTS.md「依赖」）。
// 类型必须和 `desktop/src/launch.rs`、`desktop/src/main.rs` 的 serde 输出保持一致：
// 外壳那边改字段，这里要跟着改，否则 `tsc` 报错就是提醒（PLAN §4.14「约定」）。

import type { TFn } from "./i18n";

/** `crew serve` 跑在哪（`launch::Location`，serde 用 `kind` 标签）。 */
export type Location = { kind: "native" } | { kind: "wsl"; distro: string };

/** 外壳为一个运行位置记住的东西（`launch::Spot`）。 */
export interface Spot {
  /** 用户在「高级」里填的路径；只有 `pinned` 时它才优先于自带 / 探测到的 crew。 */
  exe: string;
  pinned: boolean;
  /** WSL 探测上次找到的 crew-rs；用之前会再核对一次。 */
  found: string;
  workdir: string;
}

/** 外壳自己的配置文件（`launch::Config`）。 */
export interface Config {
  last: Location | null;
  native: Spot;
  wsl: Record<string, Spot>;
  /** 网页上次的界面语言，网页换语言时经 `set_ui_lang` 告诉外壳（PLAN §4.31.1）。 */
  ui_lang: string | null;
  /** 网页上次的主题，经 `set_ui_theme` 告诉外壳。 */
  ui_theme: string | null;
}

/** 要显示在窗口里的失败（`launch::Problem`）。 */
export interface Problem {
  message: string;
  hint: string;
  stderr: string[];
  /** 要修的地方在「高级」，页面据此展开它。 */
  open_advanced: boolean;
}

/** `get_state` 的回复（`main::StateView`）。 */
export interface StateView {
  config: Config;
  distros: string[];
  windows: boolean;
  home: string;
  /** 外壳旁边自带的 crew，存在时才有（本机模式的默认）。 */
  bundled: string | null;
  config_path: string;
  /** 配置解析失败、上一次启动失败、或者 `crew serve` 死掉的原因；下一次启动时外壳清掉它。 */
  error: Problem | null;
  /** 外壳正按保存的选择启动（还没打开员工页）；这时选择页只显示进度。 */
  starting: Location | null;
  /** 同 `config.ui_lang`：网页的语言由外壳转述给选择页。 */
  ui_lang: string | null;
  /** 网页上次的主题（`dark` / `light`，网页经 `set_ui_theme` 报给外壳）；没有时跟系统。 */
  ui_theme: string | null;
}

/**
 * 打开时只显示进度、不显示表单的情形：外壳正按保存的选择启动。网页设置里「切换运行位置」
 * 打开的页面带 `?choose`，总是给表单。`search` 是 `window.location.search`。
 */
export function startingShown(state: StateView, search: string): Location | null {
  return new URLSearchParams(search).has("choose") ? null : state.starting;
}

/** 外壳转述的主题；不认识的值当作没有（跟系统）。 */
export function themeOf(value: string | null): "dark" | "light" | null {
  return value === "dark" || value === "light" ? value : null;
}

/** 托盘两项在一种语言下的文字（`tray::TrayTexts`）。 */
export interface TrayTexts {
  open: string;
  quit: string;
}

interface TauriGlobal {
  core: {
    invoke: (command: string, args?: Record<string, unknown>) => Promise<unknown>;
  };
}

declare global {
  interface Window {
    __TAURI__?: TauriGlobal;
  }
}

/**
 * 页面被浏览器直接打开（不在外壳里）时抛的标记。这里不查词：语言由页面定，
 * `asProblem` 认出它再换成词典里的说明。
 */
const NO_SHELL: unique symbol = Symbol("no-shell");

function ipc(): TauriGlobal["core"] {
  const tauri = window.__TAURI__;
  if (tauri === undefined) throw NO_SHELL;
  return tauri.core;
}

export async function getState(): Promise<StateView> {
  return (await ipc().invoke("get_state")) as StateView;
}

/** 交给外壳启动 `crew serve`；成功后外壳打开员工页并关掉这个窗口。 */
export async function startServe(
  location: Location,
  crew: string,
  workdir: string,
): Promise<void> {
  await ipc().invoke("start", { location, crew, workdir });
}

/**
 * 把各语言的托盘文字交给外壳。之后网页换语言只经 `set_ui_lang` 报一个语言名（网页不带托盘词典），
 * 所以整张表一次给齐；`lang` 是选择页自己的语言。
 */
export async function setTrayTexts(lang: string, texts: Record<string, TrayTexts>): Promise<void> {
  await ipc().invoke("set_tray_texts", { lang, texts });
}

function isProblem(value: object): value is Problem {
  const v = value as Partial<Problem>;
  return typeof v.message === "string" && typeof v.hint === "string";
}

/**
 * 把 `invoke` 的拒绝值变成 Problem：外壳的失败是结构化的 Problem，
 * 内核层的失败（命令找不到、序列化出错）只是一句话。
 */
export function asProblem(value: unknown, t: TFn): Problem {
  if (value === NO_SHELL) {
    return {
      message: t("page is not connected to the desktop shell (Tauri IPC not found)"),
      hint: t("open crew from the Start menu or the install directory, not this page directly in a browser"),
      stderr: [],
      open_advanced: false,
    };
  }
  if (typeof value === "string") {
    return { message: value, hint: t("quit crew from the tray menu (or close the window if there is no tray icon), then open it again"), stderr: [], open_advanced: false };
  }
  if (typeof value === "object" && value !== null && isProblem(value)) {
    return {
      message: value.message,
      hint: value.hint,
      stderr: Array.isArray(value.stderr) ? value.stderr.map(String) : [],
      open_advanced: value.open_advanced === true,
    };
  }
  return { message: String(value), hint: t("quit crew from the tray menu (or close the window if there is no tray icon), then open it again"), stderr: [], open_advanced: false };
}
