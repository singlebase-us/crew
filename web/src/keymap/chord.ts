// 键的写法与一次按键认成哪个键（PLAN §4.39.3）。纯函数：不碰 DOM，不 import 别的目录。
//
// - 写法：修饰键 + 键名，用 `+` 连；两步组合键用一个空格隔开。`mod` 是 macOS 的 Cmd、其余平台的 Ctrl。
// - 认键：`strokeOf(event)` 给出有顺序的候选——带 Ctrl / Alt / Meta 的先按物理键（`code`，美式键位）、
//   再按 `key`；不带的可打印字符按输入的字符、不看 Shift，命名键 Shift 要完全一致。
// - 规范形：解出 `mod` 后，第二步里与第一步相同的修饰键去掉（按完 `Ctrl+K` 先松开 Ctrl 再按也算，用户 2026-12-03）。

export type Platform = "mac" | "windows" | "linux";

/** 写出来的一步：`mod` 还没按平台解开。键名已规范化（小写；`+` 写 `plus`，`\` 写 `backslash`）。 */
export interface KeyStroke {
  mod: boolean;
  ctrl: boolean;
  alt: boolean;
  shift: boolean;
  meta: boolean;
  key: string;
}

/** 写出来的一个键：一步或两步。 */
export type KeySeq = readonly KeyStroke[];

/** 按平台解开 `mod` 之后的一步；比较一律用它的文字形式（`strokeText`）。 */
export interface Stroke {
  ctrl: boolean;
  alt: boolean;
  shift: boolean;
  meta: boolean;
  key: string;
}

/**
 * 一条「为什么不行」：英文原句（模板，调用方 `t(text, values)`；这个目录不 import `i18n/`）与占位符的值。
 * 横幅与录制框显示同一组原因（KB2 评审 P2-2）。
 */
export interface Reason {
  readonly text: string;
  readonly values?: Readonly<Record<string, string>>;
}

/** 原因的英文全文（报错、测试用；界面一律 `t(reason.text, reason.values)`）。 */
export function reasonText(reason: Reason): string {
  return reason.text.replace(/\{(\w+)\}/gu, (whole, name: string) => reason.values?.[name] ?? whole);
}

function why(text: string, values?: Record<string, string>): Reason {
  return values === undefined ? { text } : { text, values };
}

export type Parsed = { ok: true; seq: KeySeq } | { ok: false; reason: Reason };

const MODIFIER_NAMES: Readonly<Record<string, "mod" | "ctrl" | "alt" | "shift" | "meta">> = {
  mod: "mod",
  ctrl: "ctrl",
  alt: "alt",
  shift: "shift",
  meta: "meta",
  cmd: "meta",
  win: "meta",
  super: "meta",
};

const FUNCTION_KEYS: readonly string[] = Array.from({ length: 24 }, (_, i) => `f${i + 1}`);

/** 命名键：不是一个可打印字符的键（F 键、方向键、空格…）。不带修饰键时 Shift 要完全一致。 */
const NAMED_KEYS: ReadonlySet<string> = new Set([
  ...FUNCTION_KEYS,
  "left",
  "right",
  "up",
  "down",
  "pageup",
  "pagedown",
  "home",
  "end",
  "insert",
  "delete",
  "backspace",
  "tab",
  "enter",
  "escape",
  "space",
  "contextmenu",
  ...Array.from({ length: 10 }, (_, i) => `numpad${i}`),
  "numpad_add",
  "numpad_subtract",
  "numpad_multiply",
  "numpad_divide",
  "numpad_decimal",
]);

/** 美式键盘上的可打印键：带 Ctrl / Alt / Meta 时只能写这些（按物理位置认，PLAN §4.39.3）。 */
const US_PRINTABLE: ReadonlySet<string> = new Set([
  ..."abcdefghijklmnopqrstuvwxyz0123456789",
  "`",
  "-",
  "=",
  "[",
  "]",
  "backslash",
  ";",
  "'",
  ",",
  ".",
  "/",
  "plus",
]);

/** `KeyboardEvent.code` → 美式键位的键名。 */
const CODE_NAMES: Readonly<Record<string, string>> = {
  Backquote: "`",
  Minus: "-",
  Equal: "=",
  BracketLeft: "[",
  BracketRight: "]",
  Backslash: "backslash",
  Semicolon: ";",
  Quote: "'",
  Comma: ",",
  Period: ".",
  Slash: "/",
  ArrowLeft: "left",
  ArrowRight: "right",
  ArrowUp: "up",
  ArrowDown: "down",
  PageUp: "pageup",
  PageDown: "pagedown",
  Home: "home",
  End: "end",
  Insert: "insert",
  Delete: "delete",
  Backspace: "backspace",
  Tab: "tab",
  Enter: "enter",
  NumpadEnter: "enter",
  Escape: "escape",
  Space: "space",
  ContextMenu: "contextmenu",
  NumpadAdd: "numpad_add",
  NumpadSubtract: "numpad_subtract",
  NumpadMultiply: "numpad_multiply",
  NumpadDivide: "numpad_divide",
  NumpadDecimal: "numpad_decimal",
};

/** `KeyboardEvent.key` 里的命名键 → 键名。 */
const KEY_NAMES: Readonly<Record<string, string>> = {
  ArrowLeft: "left",
  ArrowRight: "right",
  ArrowUp: "up",
  ArrowDown: "down",
  PageUp: "pageup",
  PageDown: "pagedown",
  Home: "home",
  End: "end",
  Insert: "insert",
  Delete: "delete",
  Backspace: "backspace",
  Tab: "tab",
  Enter: "enter",
  Escape: "escape",
  ContextMenu: "contextmenu",
};

function isSingleChar(text: string): boolean {
  return [...text].length === 1 && !/\s/u.test(text);
}

/** 这个键名是一个可打印字符（`a`、`?`、`backslash`），不是命名键。 */
export function isPrintable(key: string): boolean {
  return !NAMED_KEYS.has(key);
}

export function isFunctionKey(key: string): boolean {
  return FUNCTION_KEYS.includes(key);
}

/** 一个键名（写法里的最后一段）规范化；认不出返回 null。 */
function keyNameOf(part: string): string | null {
  const lower = part.toLowerCase();
  if (lower === "\\") return "backslash";
  if (NAMED_KEYS.has(lower) || US_PRINTABLE.has(lower)) return lower;
  return isSingleChar(lower) ? lower : null;
}

/** 解析一个键的写法（`"mod+shift+t"`、`"mod+k mod+backslash"`、`"?"`）。 */
export function parseKeys(text: string): Parsed {
  const trimmed = text.trim();
  if (trimmed === "") return { ok: false, reason: why("The key is empty") };
  const steps = trimmed.split(" ");
  if (steps.includes("")) return { ok: false, reason: why("Separate the two steps with one space") };
  if (steps.length > 2) return { ok: false, reason: why("A key has at most two steps") };
  const seq: KeyStroke[] = [];
  for (const step of steps) {
    const parts = step.split("+");
    const last = parts[parts.length - 1] ?? "";
    if (last === "") return { ok: false, reason: why('"{step}" has no key after +: write plus for the + key', { step }) };
    const stroke: KeyStroke = { mod: false, ctrl: false, alt: false, shift: false, meta: false, key: "" };
    for (const part of parts.slice(0, -1)) {
      const modifier = MODIFIER_NAMES[part.toLowerCase()];
      if (modifier === undefined) return { ok: false, reason: why('"{part}" is not a modifier: use ctrl, alt, shift, meta or mod', { part }) };
      stroke[modifier] = true;
    }
    if (MODIFIER_NAMES[last.toLowerCase()] !== undefined) return { ok: false, reason: why('"{step}" has only modifiers: add a key', { step }) };
    const key = keyNameOf(last);
    if (key === null) return { ok: false, reason: why('"{key}" is not a key name', { key: last }) };
    stroke.key = key;
    const modified = stroke.mod || stroke.ctrl || stroke.alt || stroke.meta;
    if (modified && !NAMED_KEYS.has(key) && !US_PRINTABLE.has(key)) {
      return { ok: false, reason: why('"{key}" works only without Ctrl, Alt or Cmd: name the key as on a US keyboard', { key: last }) };
    }
    if (!modified && stroke.shift && isPrintable(key)) {
      return { ok: false, reason: why("Shift is part of the character: write {key} instead", { key }) };
    }
    seq.push(stroke);
  }
  return { ok: true, seq };
}

/**
 * 不带 Ctrl / Alt / Cmd 的 Esc、Tab、Enter（带不带 Shift 都算）：弹层与焦点的键。永远不能绑（PLAN §4.39.5），
 * 录制框也不收它们（取消、走焦点、保存，§4.39.6）。
 */
export function isDialogKey(stroke: Stroke): boolean {
  return !stroke.ctrl && !stroke.alt && !stroke.meta && (stroke.key === "escape" || stroke.key === "tab" || stroke.key === "enter");
}

/** 规范化后的写法：`mod`、`ctrl`、`alt`、`shift`、`meta` 的顺序，小写。 */
export function printKeys(seq: KeySeq): string {
  return seq
    .map((s) =>
      [s.mod && "mod", s.ctrl && "ctrl", s.alt && "alt", s.shift && "shift", s.meta && "meta", s.key].filter(Boolean).join("+"),
    )
    .join(" ");
}

/** 按平台解开 `mod`。 */
export function resolveStroke(stroke: KeyStroke, platform: Platform): Stroke {
  const mac = platform === "mac";
  return {
    ctrl: stroke.ctrl || (stroke.mod && !mac),
    alt: stroke.alt,
    shift: stroke.shift,
    meta: stroke.meta || (stroke.mod && mac),
    key: stroke.key,
  };
}

/** 规范形：解开 `mod`，第二步去掉第一步已有的修饰键。共用判断、分发、「与默认相同」都按它比。 */
export function canonical(seq: KeySeq, platform: Platform): Stroke[] {
  const steps = seq.map((s) => resolveStroke(s, platform));
  const [first, second] = steps;
  if (first === undefined || second === undefined) return steps;
  return [first, withoutModifiersOf(second, first)];
}

/** 去掉 `stroke` 里与 `of` 相同的修饰键（两步键的第二步：带不带第一步的修饰键都算）。 */
export function withoutModifiersOf(stroke: Stroke, of: Stroke): Stroke {
  return {
    ctrl: stroke.ctrl && !of.ctrl,
    alt: stroke.alt && !of.alt,
    shift: stroke.shift && !of.shift,
    meta: stroke.meta && !of.meta,
    key: stroke.key,
  };
}

/** 一步的比较用文字：`ctrl+alt+shift+meta+键名`。 */
export function strokeText(stroke: Stroke): string {
  return [stroke.ctrl && "ctrl", stroke.alt && "alt", stroke.shift && "shift", stroke.meta && "meta", stroke.key]
    .filter(Boolean)
    .join("+");
}

/** `strokeText` 的反向（键名里没有 `+`：`+` 写作 `plus`）。 */
export function strokeFromText(text: string): Stroke {
  const parts = text.split("+");
  const mods = new Set(parts.slice(0, -1));
  return { ctrl: mods.has("ctrl"), alt: mods.has("alt"), shift: mods.has("shift"), meta: mods.has("meta"), key: parts[parts.length - 1] ?? "" };
}

export function seqText(steps: readonly Stroke[]): string {
  return steps.map(strokeText).join(" ");
}

/** 显示用的修饰键名，按平台的习惯顺序（主修饰键在前：`Cmd+Shift+T`、`Ctrl+Alt+←`）。 */
const MODIFIER_LABELS: Readonly<Record<Platform, readonly [keyof Omit<Stroke, "key">, string][]>> = {
  mac: [
    ["meta", "Cmd"],
    ["ctrl", "Ctrl"],
    ["alt", "Option"],
    ["shift", "Shift"],
  ],
  windows: [
    ["ctrl", "Ctrl"],
    ["alt", "Alt"],
    ["shift", "Shift"],
    ["meta", "Win"],
  ],
  linux: [
    ["ctrl", "Ctrl"],
    ["alt", "Alt"],
    ["shift", "Shift"],
    ["meta", "Super"],
  ],
};

const KEY_LABELS: Readonly<Record<string, string>> = {
  left: "←",
  right: "→",
  up: "↑",
  down: "↓",
  backslash: "\\",
  plus: "Plus",
  pageup: "PageUp",
  pagedown: "PageDown",
  escape: "Esc",
  contextmenu: "Menu",
  numpad_add: "Num+",
  numpad_subtract: "Num-",
  numpad_multiply: "Num*",
  numpad_divide: "Num/",
  numpad_decimal: "Num.",
};

/** 键名显示：方向键写箭头，`backslash` 写 `\`，其余首字母大写（`F5`、`Tab`、`T`）。 */
export function keyLabel(key: string): string {
  const fixed = KEY_LABELS[key];
  if (fixed !== undefined) return fixed;
  const numpad = /^numpad(\d)$/u.exec(key);
  if (numpad !== null) return `Num${numpad[1]}`;
  return key.charAt(0).toUpperCase() + key.slice(1);
}

/** 一步的显示：修饰键按平台写（`Cmd` / `Ctrl` / `Option` / `Win` / `Super`）。 */
export function strokeLabel(stroke: Stroke, platform: Platform): string {
  const mods = MODIFIER_LABELS[platform].filter(([flag]) => stroke[flag]).map(([, label]) => label);
  return [...mods, keyLabel(stroke.key)].join("+");
}

/** 一个键的显示：照写法（不去掉第二步的修饰键），`mod` 按平台换成 Cmd / Ctrl。键位不翻译。 */
export function displayKeys(seq: KeySeq, platform: Platform): string {
  return seq.map((s) => strokeLabel(resolveStroke(s, platform), platform)).join(" ");
}

const ARIA_KEYS: Readonly<Record<string, string>> = {
  left: "ArrowLeft",
  right: "ArrowRight",
  up: "ArrowUp",
  down: "ArrowDown",
  backslash: "Backslash",
  plus: "Plus",
  pageup: "PageUp",
  pagedown: "PageDown",
  escape: "Escape",
  space: "Space",
  contextmenu: "ContextMenu",
};

/**
 * `aria-keyshortcuts` 的写法（`Control+Shift+T`）。两步键返回 null：ARIA 里空格分隔的是几种**可选**按法，
 * 没有「先按这个再按那个」的写法，写进去读屏会念成两个各自能用的键。
 */
export function ariaKeys(seq: KeySeq, platform: Platform): string | null {
  const [only, second] = seq;
  if (only === undefined || second !== undefined) return null;
  const s = resolveStroke(only, platform);
  const mods = [s.ctrl && "Control", s.alt && "Alt", s.shift && "Shift", s.meta && "Meta"].filter(Boolean);
  return [...mods, ARIA_KEYS[s.key] ?? keyLabel(s.key)].join("+");
}

/** 认键要用的事件字段（`KeyboardEvent` 天然满足）。 */
export interface KeyEventLike {
  key: string;
  code: string;
  ctrlKey: boolean;
  metaKey: boolean;
  altKey: boolean;
  shiftKey: boolean;
  isComposing?: boolean;
  /** 按住不放时浏览器自动重复的 keydown（录制框不把它当新的一步）。 */
  repeat?: boolean;
}

/** 美式键盘上的符号键（`US_PRINTABLE` 去掉字母与数字）。 */
const SYMBOL_CODES: ReadonlySet<string> = new Set([...US_PRINTABLE].filter((key) => !/^[a-z0-9]$/u.test(key)));

/** `event.code` → 键名；修饰键、`IntlBackslash` 这类不在表里的返回 null。 */
function codeName(code: string): string | null {
  const letter = /^Key([A-Z])$/u.exec(code);
  if (letter !== null) return (letter[1] ?? "").toLowerCase();
  const digit = /^(?:Digit|Numpad)(\d)$/u.exec(code);
  if (digit !== null) return code.startsWith("Numpad") ? `numpad${digit[1]}` : (digit[1] ?? null);
  const fn = /^F(\d{1,2})$/u.exec(code);
  if (fn !== null && FUNCTION_KEYS.includes(`f${fn[1]}`)) return `f${fn[1]}`;
  return CODE_NAMES[code] ?? null;
}

/** `event.key` → 键名：一个字符就是它自己（小写），命名键查表；`Process`、修饰键、`Dead` 返回 null。 */
function keyName(key: string): string | null {
  if (key === " ") return "space";
  if (key === "+") return "plus";
  if (key === "\\") return "backslash";
  if ([...key].length === 1) return key.toLowerCase();
  const fn = /^F(\d{1,2})$/u.exec(key);
  if (fn !== null && FUNCTION_KEYS.includes(`f${fn[1]}`)) return `f${fn[1]}`;
  return KEY_NAMES[key] ?? null;
}

/**
 * 一次按键认成哪些键，按顺序（PLAN §4.39.3）：
 * 1. 带 Ctrl / Alt / Meta：[按 `code` 认的, 按 `key` 认的]，相同只留一个；`code` 是美式符号键、`key` 是另一个
 *    可打印字符时反过来，按 `key` 的在前（北欧键盘的 `+`）。`key` 是 `Process`（输入法）只留按 `code` 的，
 *    `code` 为空（合成事件）只留按 `key` 的；小键盘上的数字与运算符不按 `key` 认（`Ctrl+小键盘 1` 不是 `Ctrl+1`）。
 * 2. 不带：可打印字符按 `key` 认、不看 Shift；命名键 Shift 要完全一致；`Process` 时按 `code`，按着 Shift 的
 *    可打印键不认。
 * 3. 输入法正在组字（`isComposing`）：没有候选。
 */
export function strokeOf(event: KeyEventLike): Stroke[] {
  if (event.isComposing === true) return [];
  const modified = event.ctrlKey || event.altKey || event.metaKey;
  const mods = { ctrl: event.ctrlKey, alt: event.altKey, shift: event.shiftKey, meta: event.metaKey };
  if (modified) {
    const byCode = codeName(event.code);
    let byKey = event.key === "Process" ? null : keyName(event.key);
    if (byKey !== null && event.code.startsWith("Numpad") && isPrintable(byKey)) byKey = null;
    if (byKey === byCode) byKey = null;
    const code = byCode === null ? [] : [{ ...mods, key: byCode }];
    const key = byKey === null ? [] : [{ ...mods, key: byKey }];
    // 符号键（不是字母、数字、命名键）上按出的是另一个字符时，按输入的字符认在前：北欧键盘的 `+` 在美式 `-`
    // 的位置，按物理键认会把「Ctrl 加 +」当成缩小（KB1 评审 P1-1）。字母与数字照旧物理键优先（AZERTY、输入法）。
    const symbolCode = byCode !== null && SYMBOL_CODES.has(byCode);
    return symbolCode && byKey !== null && isPrintable(byKey) ? [...key, ...code] : [...code, ...key];
  }
  if (event.key === "Process") {
    // 输入法开着、按着 Shift 的符号键：不知道实际打出的是哪个字符（`Shift+/` 可能是 `?`），不认（KB1 评审 P2-2）。
    const name = codeName(event.code);
    if (name === null || (event.shiftKey && isPrintable(name))) return [];
    return [{ ...mods, shift: isPrintable(name) ? false : event.shiftKey, key: name }];
  }
  const name = keyName(event.key);
  if (name === null) return [];
  return [{ ...mods, shift: isPrintable(name) ? false : event.shiftKey, key: name }];
}

const MODIFIER_KEY_NAMES: ReadonlySet<string> = new Set(["Control", "Meta", "Shift", "Alt", "AltGraph", "OS"]);
const MODIFIER_CODE_NAMES: ReadonlySet<string> = new Set(
  ["Control", "Shift", "Alt", "Meta", "OS"].flatMap((name) => [`${name}Left`, `${name}Right`]),
);

/**
 * 只有修饰键自己的 keydown。`key` 与 `code` 都认：Windows 上开着输入法时 Chromium 会把键报成 `key: "Process"`，
 * 这时只有 `code` 还是物理键（用户 2026-12-03：两步组合键按不出来）。
 */
export function isModifierOnly(event: Pick<KeyEventLike, "key" | "code">): boolean {
  return MODIFIER_KEY_NAMES.has(event.key) || MODIFIER_CODE_NAMES.has(event.code);
}
