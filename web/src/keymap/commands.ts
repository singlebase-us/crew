// 命令表（PLAN §4.39.2）：哪个键做什么只写在这里。分发（`keys/`）、宿主手势拦截（`keys/browser.ts`）、
// 帮助弹层、按钮提示都查它。命令说明存英文原句，由调用方 `t()`（这个目录不 import `i18n/`）。

import { canonical, parseKeys, reasonText, resolveStroke, seqText, strokeText, type KeySeq, type KeyStroke, type Platform, type Stroke } from "./chord.ts";

/**
 * 作用范围（PLAN §4.39.2）：
 * - `global`：任何时候，弹层开着也算；
 * - `app`：没有弹层；
 * - `pane`：没有弹层、工作区有聚焦格；
 * - `page`：没有弹层、焦点不在输入框 / 编辑区 / 终端、事件没被 `preventDefault`；
 * - `content`：没有弹层、事件没被 `preventDefault`，焦点在输入框里也跑。
 * 前三种在 window 捕获阶段拦下、吞掉（终端收不到）；后两种在冒泡阶段，不拦终端。
 */
export type Scope = "global" | "app" | "pane" | "page" | "content";

export type Phase = "capture" | "bubble";

export function phaseOf(scope: Scope): Phase {
  return scope === "page" || scope === "content" ? "bubble" : "capture";
}

export interface CommandDef {
  /** 稳定 id（`snake_case`）：以后 `app.toml` 的 `[keys]` 按它覆盖默认键。 */
  readonly id: string;
  /** 英文原句，调用方 `t(label, { n })`。 */
  readonly label: string;
  /** `label` 里 `{n}` 的值。 */
  readonly n?: number;
  /** 默认键（写法见 `chord.ts`）；按平台去掉系统先拿走的键见 `defaultsFor`。 */
  readonly keys: readonly string[];
  readonly scope: Scope;
}

const SIDES = [
  ["left", "to the left"],
  ["right", "to the right"],
  ["up", "above"],
  ["down", "below"],
] as const;

/** 顺序有意义：共用键分不出时靠前的赢（PLAN §4.39.5 第 4 条）。 */
export const COMMANDS: readonly CommandDef[] = [
  { id: "new_shell_tab", label: "New tab with a shell", keys: ["mod+shift+t"], scope: "app" },
  { id: "open_flow", label: "Open the team flow", keys: ["mod+shift+g"], scope: "app" },
  { id: "toggle_sidebar", label: "Toggle the sidebar", keys: ["mod+shift+b"], scope: "app" },
  { id: "toggle_rail", label: "Toggle the right sidebar", keys: ["ctrl+alt+b"], scope: "app" },
  // 两个平台都是 Ctrl：macOS 上 Cmd+Tab 归系统的应用切换器。
  { id: "next_tab", label: "Next tab", keys: ["ctrl+tab"], scope: "pane" },
  { id: "previous_tab", label: "Previous tab", keys: ["ctrl+shift+tab"], scope: "pane" },
  { id: "close_tab", label: "Close the tab", keys: ["mod+shift+w"], scope: "pane" },
  { id: "split_right", label: "Split the focused pane to the right", keys: ["mod+backslash"], scope: "pane" },
  { id: "split_down", label: "Split the focused pane downward", keys: ["mod+k mod+backslash"], scope: "pane" },
  ...Array.from({ length: 8 }, (_, i): CommandDef => ({
    id: `focus_pane_${i + 1}`,
    label: "Focus pane {n}",
    n: i + 1,
    keys: [`mod+${i + 1}`],
    scope: "pane",
  })),
  ...SIDES.map(([side, where]): CommandDef => ({ id: `focus_${side}`, label: `Focus the pane ${where}`, keys: [`mod+k mod+${side}`], scope: "pane" })),
  ...SIDES.map(([side]): CommandDef => ({
    id: `move_pane_${side}`,
    label: `Move the focused pane ${side}`,
    keys: [`mod+alt+${side}`],
    scope: "pane",
  })),
  // `mod+plus`：键盘上单独有 `+` 键的布局（德语、北欧）；`mod+shift+plus`：`+` 要按 Shift 的布局（瑞士 `Shift+1`）。
  {
    id: "zoom_in",
    label: "Zoom in (terminal font inside a terminal, the interface elsewhere)",
    keys: ["mod+=", "mod+shift+=", "mod+plus", "mod+shift+plus", "mod+numpad_add"],
    scope: "global",
  },
  { id: "zoom_out", label: "Zoom out", keys: ["mod+-", "mod+shift+-", "mod+numpad_subtract"], scope: "global" },
  { id: "zoom_reset", label: "Reset zoom", keys: ["mod+0", "mod+numpad0"], scope: "global" },
  // macOS 上 Cmd+S 与 Ctrl+S 都存；Windows / Linux 上 `meta+s` 落在系统名单上，`defaultsFor` 去掉。
  { id: "save", label: "Save the profile being edited", keys: ["mod+s", "ctrl+s", "meta+s"], scope: "content" },
  { id: "focus_search", label: "Focus the search box", keys: ["/"], scope: "page" },
  { id: "help", label: "Show keyboard shortcuts", keys: ["?"], scope: "page" },
];

export function commandById(id: string): CommandDef | undefined {
  return COMMANDS.find((command) => command.id === id);
}

/** 固定行：控件自己的键与依赖浏览器原生事件的键，列出但不能改（PLAN §4.39.2）。 */
export interface FixedRow {
  readonly id: string;
  readonly label: string;
  /**
   * 写法同命令表。终端复制粘贴的键按平台从 `term/clipboardKeys.ts` 推出、由调用方给（这里是空表）；
   * `wheel_zoom` 不是键，也是空表。
   */
  readonly keys: readonly string[];
}

export const FIXED_ROWS: readonly FixedRow[] = [
  { id: "terminal_copy", label: "Copy the selection in the terminal", keys: [] },
  { id: "terminal_paste", label: "Paste into the terminal", keys: [] },
  { id: "close_overlay", label: "Close a dialog / leave the search box", keys: ["escape"] },
  { id: "search_submit", label: "Open the first match from the search box", keys: ["enter"] },
  { id: "move_tab", label: "Move a tab left or right", keys: ["alt+left", "alt+right"] },
  { id: "move_row", label: "Move a row up or down in the left column", keys: ["alt+up", "alt+down"] },
  { id: "submit_form", label: "Save the memory form", keys: ["ctrl+enter", "meta+enter"] },
  { id: "open_menu", label: "Menu for a tab or a pane", keys: ["shift+f10", "contextmenu"] },
  { id: "wheel_zoom", label: "Zoom with Ctrl and the mouse wheel", keys: [] },
  { id: "splitter_keys", label: "Resize with the arrow keys, Home and End on a divider", keys: ["left", "right", "up", "down", "home", "end", "enter"] },
];

export function fixedRow(id: string): FixedRow | undefined {
  return FIXED_ROWS.find((row) => row.id === id);
}

/** 宿主（WebView）会做、应用不想要的动作。 */
export type HostGesture = "reload" | "history" | "zoom" | "backspace" | "find";

export interface HostGestureKeys {
  readonly gesture: HostGesture;
  readonly keys: readonly string[];
  /** 另外按着别的修饰键也算（`Ctrl+F5`、`Ctrl+Alt+←` 宿主照样刷新 / 后退）。 */
  readonly extraModifiers: boolean;
}

function defaultKeysOf(id: string): readonly string[] {
  return commandById(id)?.keys ?? [];
}

/**
 * 宿主手势的键（PLAN §4.39.5「宿主手势」）：不是命令，不进帮助与设置，以后 `[keys]` 也改不了。缩放一类是
 * 三条缩放命令的**默认**键再加带 Shift 的几种：用户改掉或解绑缩放命令后，这些键照样不让 WebView 整页缩放。
 */
export const HOST_GESTURES: readonly HostGestureKeys[] = [
  { gesture: "reload", keys: ["f5"], extraModifiers: true },
  { gesture: "reload", keys: ["mod+r", "mod+shift+r"], extraModifiers: false },
  { gesture: "history", keys: ["alt+left", "alt+right"], extraModifiers: true },
  {
    gesture: "zoom",
    keys: [
      ...defaultKeysOf("zoom_in"),
      ...defaultKeysOf("zoom_out"),
      ...defaultKeysOf("zoom_reset"),
      "mod+shift+0",
      "mod+shift+numpad_add",
      "mod+shift+numpad_subtract",
      "mod+shift+numpad0",
    ],
    extraModifiers: false,
  },
  { gesture: "backspace", keys: ["backspace", "shift+backspace"], extraModifiers: false },
  // 查找条（crew-rs#439）：`Ctrl+Shift+G` 是 `open_flow` 的默认键，弹层开着、解绑或组字时命令不接，
  // 漏给宿主就弹出 WebView 的查找条。macOS 上是 Cmd：Ctrl+F 是 CodeMirror 的 emacs 式光标右移，不拦。
  { gesture: "find", keys: ["mod+f", "mod+g", "mod+shift+g", "f3", "shift+f3"], extraModifiers: false },
];

export function parsedOrThrow(text: string): KeySeq {
  const parsed = parseKeys(text);
  // 命令表与宿主手势表是代码里的常量，写错是程序错误（`commands.test.ts` 逐条解析，测试先拦）。
  if (!parsed.ok) throw new Error(`keymap: bad built-in key "${text}": ${reasonText(parsed.reason)}`);
  return parsed.seq;
}

interface HostStroke {
  gesture: HostGesture;
  stroke: Stroke;
  extraModifiers: boolean;
}

const hostStrokes = new Map<Platform, readonly HostStroke[]>();

function hostStrokesFor(platform: Platform): readonly HostStroke[] {
  let list = hostStrokes.get(platform);
  if (list === undefined) {
    list = HOST_GESTURES.flatMap((entry) =>
      entry.keys.map((text) => ({ gesture: entry.gesture, stroke: canonical(parsedOrThrow(text), platform)[0] as Stroke, extraModifiers: entry.extraModifiers })),
    );
    hostStrokes.set(platform, list);
  }
  return list;
}

/** 这次按键（候选按顺序）是哪种宿主手势；不是返回 null。 */
export function hostGestureOf(candidates: readonly Stroke[], platform: Platform): HostGesture | null {
  for (const candidate of candidates) {
    const hit = hostStrokesFor(platform).find((entry) => strokeMatches(candidate, entry.stroke, entry.extraModifiers));
    if (hit !== undefined) return hit.gesture;
  }
  return null;
}

function strokeMatches(got: Stroke, want: Stroke, extraModifiers: boolean): boolean {
  if (!extraModifiers) return strokeText(got) === strokeText(want);
  if (got.key !== want.key) return false;
  return (!want.ctrl || got.ctrl) && (!want.alt || got.alt) && (!want.shift || got.shift) && (!want.meta || got.meta);
}

/** 本平台「系统先拿走、页面收不到」的键（PLAN §4.39.5）：`refuse` 有出处，`warn` 只凭经验（KB4 实测后再定）。 */
export type SystemTake = "refuse" | "warn";

const SYSTEM_REFUSED: Readonly<Record<Platform, readonly string[]>> = {
  // Tauri 默认菜单（tauri 2.12.7 `menu/menu.rs` 的 `Menu::default`，muda 0.20.0 的加速键）与系统的切换器、Spotlight。
  mac: ["cmd+q", "cmd+w", "cmd+h", "cmd+alt+h", "cmd+m", "ctrl+cmd+f", "cmd+z", "cmd+shift+z", "cmd+x", "cmd+a", "cmd+tab", "cmd+space"],
  windows: ["alt+tab", "alt+f4", "ctrl+alt+delete"],
  linux: [],
};

/**
 * 这个键会不会被系统先拿走。任何一步被拿走都算；按写法逐步解开 `mod` 来比（不用规范形：规范形去掉了第二步
 * 重复的修饰键，`mod+k mod+q` 的第二步按下去仍是 Cmd+Q）。
 */
export function systemTakes(seq: KeySeq, platform: Platform): SystemTake | null {
  const refused = new Set(SYSTEM_REFUSED[platform].map((text) => strokeText(resolveStroke(parsedOrThrow(text)[0] as KeyStroke, platform))));
  let take: SystemTake | null = null;
  for (const step of seq.map((stroke) => resolveStroke(stroke, platform))) {
    if (refused.has(strokeText(step))) return "refuse";
    // Windows 的 Win 组合多数归 Explorer，`Alt+Space` 是窗口菜单；Linux 的 Super 常被 GNOME / KDE 占用。
    if (platform !== "mac" && step.meta) take = "warn";
    if (platform === "windows" && step.alt && !step.ctrl && !step.shift && !step.meta && step.key === "space") take = "warn";
  }
  return take;
}

/**
 * 本平台的默认键：命令表里写的默认键去掉落在系统名单上的（拒绝、警告两级都去掉），再去掉规范形重复的（`save` 的
 * `mod+s` 与 `ctrl+s` 在 Windows / Linux 上是同一个键）。目前去掉的只有 `save` 的几个（PLAN §4.39.5「默认表」）。
 */
export function defaultsFor(platform: Platform): ReadonlyMap<string, readonly string[]> {
  return new Map(
    COMMANDS.map((command) => {
      const seen = new Set<string>();
      const keys = command.keys.filter((text) => {
        const parsed = parsedOrThrow(text);
        const same = seqText(canonical(parsed, platform));
        if (systemTakes(parsed, platform) !== null || seen.has(same)) return false;
        seen.add(same);
        return true;
      });
      return [command.id, keys];
    }),
  );
}
