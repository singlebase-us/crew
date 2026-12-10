// 有效键表与「一次按键此刻跑哪条」（PLAN §4.39.5）。纯函数，分发（`keys/`）与以后的设置页共用。
//
// `resolveKeymap` 先校验 `app.toml` 的 `[keys]`（坏值、忽略的 id、警告），再交给 `buildKeymap` 把写法变成键表；
// `pick` / `pickSecond` 按四条顺序挑命令，`describeShare` 说明共用键在什么处境下跑哪条。

import {
  ariaKeys,
  canonical,
  displayKeys,
  isDialogKey,
  isFunctionKey,
  isPrintable,
  parseKeys,
  printKeys,
  resolveStroke,
  seqText,
  strokeFromText,
  strokeText,
  withoutModifiersOf,
  type KeySeq,
  type KeyStroke,
  type Platform,
  type Reason,
  type Stroke,
} from "./chord.ts";
import { COMMANDS, FIXED_ROWS, commandById, defaultsFor, fixedRow, parsedOrThrow, phaseOf, systemTakes, type Phase, type Scope } from "./commands.ts";

/** 一条命令的一个键。 */
export interface Binding {
  readonly id: string;
  readonly scope: Scope;
  readonly phase: Phase;
  /** 照写的（显示、以后写回文件用）。 */
  readonly written: KeySeq;
  /** 规范形（比较用，`chord.ts` 的 `canonical`）。 */
  readonly steps: readonly Stroke[];
  /** 来自用户的 `[keys]`（共用时先于默认键，命令跑了一律 `preventDefault`）。 */
  readonly user: boolean;
  /** 命令在命令表里的位置：共用键分不出时靠前的赢。 */
  readonly order: number;
}

export interface Keymap {
  readonly platform: Platform;
  /** 按命令表顺序；同一条命令的几个键按写的顺序。 */
  readonly bindings: readonly Binding[];
}

/**
 * 按平台算出键表：默认键（`defaultsFor`），`overrides` 里写了的命令整条取代（`[]` = 解绑）。不认识的 id
 * 与解析不了的键在这里直接跳过——报告它们是 KB2 校验的事。
 */
export function buildKeymap(platform: Platform, overrides: Readonly<Record<string, readonly string[]>> = {}): Keymap {
  const defaults = defaultsFor(platform);
  const bindings: Binding[] = [];
  COMMANDS.forEach((command, order) => {
    const own = Object.hasOwn(overrides, command.id) ? overrides[command.id] : undefined;
    const texts = own ?? defaults.get(command.id) ?? [];
    // 同一条命令里规范形相同的键只留第一个（默认表在 `defaultsFor` 里已去过；`[keys]` 里 `mod+t` 与 `ctrl+t`
    // 在 Windows / Linux 上是同一个键，不算写错）。
    const seen = new Set<string>();
    for (const text of texts) {
      const parsed = own === undefined ? { ok: true as const, seq: parsedOrThrow(text) } : parseKeys(text);
      if (!parsed.ok) continue;
      const same = seqText(canonical(parsed.seq, platform));
      if (seen.has(same)) continue;
      seen.add(same);
      bindings.push({
        id: command.id,
        scope: command.scope,
        phase: phaseOf(command.scope),
        written: parsed.seq,
        steps: canonical(parsed.seq, platform),
        user: own !== undefined,
        order,
      });
    }
  });
  return { platform, bindings };
}

const defaults = new Map<Platform, Keymap>();

/** 只有默认键的键表（按平台缓存，引用不变）。 */
export function defaultKeymap(platform: Platform): Keymap {
  let keymap = defaults.get(platform);
  if (keymap === undefined) {
    keymap = buildKeymap(platform);
    defaults.set(platform, keymap);
  }
  return keymap;
}

export function bindingsOf(keymap: Keymap, id: string): readonly Binding[] {
  return keymap.bindings.filter((binding) => binding.id === id);
}

/** 一条命令每个键的显示（`Ctrl+Shift+T`）；解绑时是空表。 */
export function labelsOf(keymap: Keymap, id: string): string[] {
  return bindingsOf(keymap, id).map((binding) => displayKeys(binding.written, keymap.platform));
}

/** 代码里写死的一个键（固定行这类不进键表的）按平台的显示：`builtInLabel("mod+enter", "mac")` 是 `Cmd+Enter`。 */
export function builtInLabel(text: string, platform: Platform): string {
  return displayKeys(parsedOrThrow(text), platform);
}

/** 一条命令的 `aria-keyshortcuts`：单步键用空格连起来；没有单步键时 null（不写这个属性）。 */
export function ariaOf(keymap: Keymap, id: string): string | null {
  const list = bindingsOf(keymap, id).flatMap((binding) => ariaKeys(binding.written, keymap.platform) ?? []);
  return list.length === 0 ? null : list.join(" ");
}

/** 共用键的四条顺序里后三条（第一条「范围成立」由调用方的 `applies` 筛）：捕获先于冒泡，用户键先于默认，命令表靠前的先。 */
function rank(a: Binding, b: Binding): number {
  if (a.phase !== b.phase) return a.phase === "capture" ? -1 : 1;
  if (a.user !== b.user) return a.user ? -1 : 1;
  return a.order - b.order;
}

export type Picked =
  /** 跑这一条（单步键）。 */
  | { kind: "run"; binding: Binding }
  /** 排第一的是两步键：吞下前缀、等第二步。`prefix` 是第一步的 `strokeText`。 */
  | { kind: "wait"; prefix: string };

/**
 * 一组候选此刻跑哪条（PLAN §4.39.5）。候选逐个看：第一个候选有范围成立的命令（或两步键前缀）就用它，
 * 一条也没有才试下一个。同一个候选上按 `rank` 排，排第一的是单步键就跑它，是两步键就等。
 */
export function pick(keymap: Keymap, candidates: readonly Stroke[], applies: (binding: Binding) => boolean): Picked | null {
  for (const candidate of candidates) {
    const text = strokeText(candidate);
    const top = keymap.bindings.filter((binding) => binding.steps[0] !== undefined && strokeText(binding.steps[0]) === text && applies(binding)).sort(rank)[0];
    if (top === undefined) continue;
    return top.steps.length === 1 ? { kind: "run", binding: top } : { kind: "wait", prefix: text };
  }
  return null;
}

/**
 * 两步键的第二步：带不带第一步的修饰键都算，其余修饰键要一致（按规范形比）。没有续上的返回 null。
 */
export function pickSecond(keymap: Keymap, prefix: string, candidates: readonly Stroke[], applies: (binding: Binding) => boolean): Binding | null {
  const first = strokeFromText(prefix);
  for (const candidate of candidates) {
    const text = strokeText(withoutModifiersOf(candidate, first));
    const top = keymap.bindings
      .filter((binding) => {
        const [one, two] = binding.steps;
        return one !== undefined && two !== undefined && strokeText(one) === prefix && strokeText(two) === text && applies(binding);
      })
      .sort(rank)[0];
    if (top !== undefined) return top;
  }
  return null;
}

/**
 * 固定行占用的键：`reserved` 是终端复制粘贴的键（按平台由 `term/clipboardKeys.ts` 的 `clipboardChords` 推出，
 * 由调用方传进来：`keymap/` 不 import `term/`）。
 */
function fixedStrokes(platform: Platform, reserved: readonly string[]): Set<string> {
  const out = new Set<string>();
  for (const text of reserved) {
    const [stroke] = canonical(parsedOrThrow(text), platform);
    if (stroke !== undefined) out.add(strokeText(stroke));
  }
  for (const row of FIXED_ROWS) {
    // 拖动条上的方向键、Home、End 与搜索框的 Enter 是元素自己的键，只在不带修饰键时生效；它们已由
    // 「页面命令不能用不带修饰键的命名键」「不能单独绑 Esc / Tab / Enter」挡住，这里只收带修饰键的。
    for (const text of row.keys) {
      const [stroke] = canonical(parsedOrThrow(text), platform);
      if (stroke !== undefined && (stroke.ctrl || stroke.alt || stroke.shift || stroke.meta || stroke.key === "contextmenu")) out.add(strokeText(stroke));
    }
  }
  return out;
}

/**
 * 一个键绑给某个范围的命令时为什么不行（PLAN §4.39.5「坏值」里与写法无关的几条）；空表 = 可以。
 * 系统「可能」拿走的键只是警告，不在这里。
 */
export function refusalsOf(seq: KeySeq, scope: Scope, platform: Platform, reserved: readonly string[]): Reason[] {
  const reasons: Reason[] = [];
  const resolved = seq.map((stroke) => resolveStroke(stroke, platform));
  const capture = phaseOf(scope) === "capture";
  if (resolved.some(isDialogKey)) reasons.push({ text: "Esc, Tab and Enter without Ctrl, Alt or Cmd belong to dialogs and focus" });
  const [first] = resolved;
  if (first !== undefined) {
    const bare = !first.ctrl && !first.alt && !first.meta;
    if ((capture || scope === "content") && bare && !isFunctionKey(first.key)) {
      reasons.push({ text: "This command also runs in terminals and text boxes: the key needs Ctrl, Alt, Cmd or a function key" });
    }
    if (scope === "page" && bare && !isPrintable(first.key) && !isFunctionKey(first.key)) {
      reasons.push({ text: "Lists, buttons and scrolling use this key: add Ctrl, Alt or Cmd" });
    }
    if (fixedStrokes(platform, reserved).has(strokeText(first))) reasons.push({ text: "A fixed key uses this key" });
  }
  if (resolved.length > 1 && !capture) reasons.push({ text: "Only commands that work in terminals take two-step keys" });
  if (systemTakes(seq, platform) === "refuse") reasons.push({ text: "The system takes this key before crew sees it" });
  return reasons;
}

/** 一条命令最多几个键（PLAN §4.39.4）。 */
export const MAX_KEYS_PER_COMMAND = 8;

/** 坏值的一条原因：`written` 是文件里写的那个键（整条的问题，如「不是字符串」，为 null）。 */
export interface KeyReason {
  readonly written: string | null;
  readonly reason: Reason;
}

/**
 * `[keys]` 的一条问题（PLAN §4.39.5，横幅与 §4.36.8 的同列）：
 * - `bad`：这条命令用默认键（`id === null` 是 `keys` 本身不是表，全部用默认）；`used` 是用上的默认键的显示，
 *   `reasons` 逐条带着写的键与原因（原因是英文模板，调用方 `t()`，与录制框共用）；
 * - `ignored`：不认识的 id，或固定行（`fixed`，不能改）。
 */
export type KeyProblem =
  | { readonly kind: "bad"; readonly id: string | null; readonly raw: unknown; readonly reasons: readonly KeyReason[]; readonly used: readonly string[] }
  | { readonly kind: "ignored"; readonly id: string; readonly fixed: boolean };

/**
 * 把键绑给捕获阶段命令时，终端里的程序丢掉什么（PLAN §4.39.5「终端」）；只是警告。
 * - `control`：控制字符，`what` 是常用的那几个的英文说明（`interrupt`），其余为 null；
 * - `meta`：readline 的 Meta 键（macOS 上 Option 加字母还会打出字符）；
 * - `altgr`：Windows 上 Ctrl+Alt 就是 AltGr，打不出 `@` 这类字符；
 * - `function`：全屏程序（htop、mc）用的 F1–F12。
 */
export type TerminalLoss = "control" | "meta" | "altgr" | "function";

export type KeyWarning =
  /** 没有出处、只凭经验：系统可能先拿走（Windows / Linux 的 Win / Super 组合、Windows 的 Alt+Space）。 */
  | { readonly kind: "system" }
  | { readonly kind: "terminal"; readonly loss: TerminalLoss; readonly key: string; readonly what: string | null };

/** 一个键的一条警告：`written` 是这个键照写的规范化写法（`printKeys`）。 */
export interface BindingWarning {
  readonly id: string;
  readonly written: string;
  readonly warning: KeyWarning;
}

/** 终端里常用、点名说明的控制字符（英文原句，调用方 `t()`）。 */
const CONTROL_USES: Readonly<Record<string, string>> = {
  c: "interrupt",
  d: "end of input",
  z: "suspend",
  r: "reverse search",
  w: "delete a word",
  u: "delete to the line start",
  k: "delete to the line end",
  l: "clear the screen",
  a: "go to the line start",
  e: "go to the line end",
  "[": "Esc",
};

function isLetter(key: string): boolean {
  return /^[a-z]$/u.test(key);
}

function isDigit(key: string): boolean {
  return /^[0-9]$/u.test(key);
}

/**
 * 这个键绑给某个范围的命令时的警告（不拒绝）。终端警告只对捕获阶段命令（冒泡阶段的不拦终端）；
 * `ctrl+backslash`、`ctrl+4` 不警告：它们是 0x1c，crew 本来就不发（PLAN §4.39.1）。
 */
export function warningsOf(seq: KeySeq, scope: Scope, platform: Platform): KeyWarning[] {
  const warnings: KeyWarning[] = [];
  if (systemTakes(seq, platform) === "warn") warnings.push({ kind: "system" });
  if (phaseOf(scope) !== "capture") return warnings;
  for (const stroke of seq.map((step) => resolveStroke(step, platform))) {
    const key = strokeText(stroke);
    const loss = terminalLoss(stroke, platform);
    if (loss === null) continue;
    const what = loss === "control" ? (CONTROL_USES[stroke.key] ?? null) : null;
    warnings.push({ kind: "terminal", loss, key, what });
  }
  return warnings;
}

function terminalLoss(stroke: Stroke, platform: Platform): TerminalLoss | null {
  if (stroke.meta) return null;
  if (stroke.ctrl && stroke.alt) return platform === "windows" && isPrintable(stroke.key) ? "altgr" : null;
  if (stroke.ctrl) {
    if (stroke.shift) return null;
    return isLetter(stroke.key) || stroke.key === "[" || stroke.key === "]" || stroke.key === "space" ? "control" : null;
  }
  if (stroke.alt) return isLetter(stroke.key) || isDigit(stroke.key) ? "meta" : null;
  if (stroke.shift) return null;
  return /^f([1-9]|1[0-2])$/u.test(stroke.key) ? "function" : null;
}

/** `resolveKeymap` 的结果：有效键表、`[keys]` 的问题（进横幅）、各键的警告（设置页显示，不进横幅）。 */
export interface ResolvedKeymap {
  readonly keymap: Keymap;
  readonly problems: readonly KeyProblem[];
  readonly warnings: readonly BindingWarning[];
}

/**
 * `[keys]` 的原始值（`app.toml` 转成的 JSON，`prefs/store.ts` 的 `keys()`；没写时 `undefined`）→ 有效键表
 * （PLAN §4.39.5）。坏的一条整条用默认键并报出来；不认识的 id 与固定行报「忽略」；`keys` 不是表时全部用默认。
 * `reserved` 是本平台终端复制粘贴占用的键（`clipboardChords(platform)`）。
 */
export function resolveKeymap(raw: unknown, platform: Platform, reserved: readonly string[]): ResolvedKeymap {
  const problems: KeyProblem[] = [];
  const overrides: Record<string, readonly string[]> = {};
  const defaults = defaultsFor(platform);
  const usedOf = (id: string): string[] => (defaults.get(id) ?? []).map((text) => displayKeys(parsedOrThrow(text), platform));
  if (raw !== undefined) {
    if (typeof raw !== "object" || raw === null || Array.isArray(raw)) {
      problems.push({ kind: "bad", id: null, raw, reasons: [{ written: null, reason: { text: "[keys] must be a table of command = key" } }], used: [] });
    } else {
      // 按命令表的顺序报：外壳转 JSON 时键按字母排，文件里的先后已经丢了（PLAN §4.39.5 第 4 条）。
      for (const command of COMMANDS) {
        if (!Object.hasOwn(raw, command.id)) continue;
        const value = (raw as Record<string, unknown>)[command.id];
        const reasons = entryRefusals(value, command.scope, platform, reserved);
        if (reasons.length > 0) {
          problems.push({ kind: "bad", id: command.id, raw: value, reasons, used: usedOf(command.id) });
          continue;
        }
        overrides[command.id] = typeof value === "string" ? [value] : (value as string[]);
      }
      // 坏值在前、忽略的在后（同 `prefs/appToml.ts` 的横幅顺序）。
      for (const id of Object.keys(raw).filter((id) => commandById(id) === undefined)) {
        problems.push({ kind: "ignored", id, fixed: fixedRow(id) !== undefined });
      }
    }
  }
  const keymap = buildKeymap(platform, overrides);
  const warnings = keymap.bindings.flatMap((binding) =>
    warningsOf(binding.written, binding.scope, platform).map((warning) => ({ id: binding.id, written: printKeys(binding.written), warning })),
  );
  return { keymap, problems, warnings };
}

/** `[keys]` 里一条命令的值为什么不能用；空表 = 能用。每个键的原因带上这个键。 */
function entryRefusals(value: unknown, scope: Scope, platform: Platform, reserved: readonly string[]): KeyReason[] {
  const texts = typeof value === "string" ? [value] : Array.isArray(value) ? (value as unknown[]) : null;
  if (texts === null || texts.some((text) => typeof text !== "string")) {
    return [{ written: null, reason: { text: "Write a key or a list of keys in quotes" } }];
  }
  if (texts.length > MAX_KEYS_PER_COMMAND) {
    return [{ written: null, reason: { text: "At most {n} keys per command", values: { n: String(MAX_KEYS_PER_COMMAND) } } }];
  }
  const reasons: KeyReason[] = [];
  for (const text of texts as string[]) {
    const parsed = parseKeys(text);
    const own = parsed.ok ? refusalsOf(parsed.seq, scope, platform, reserved) : [parsed.reason];
    reasons.push(...own.map((reason) => ({ written: text, reason })));
  }
  return reasons;
}

/** 一条命令此刻的键，照写法（`printKeys`），写回文件用。 */
export function writtenKeysOf(keymap: Keymap, id: string): string[] {
  return bindingsOf(keymap, id).map((binding) => printKeys(binding.written));
}

/**
 * 换掉一条命令的键（都算用户写的）后的键表：录制框按它算共用与谁会跑（PLAN §4.39.7）。`texts` 里解析不了的
 * 与规范形重复的跳过（同 `buildKeymap`）。
 */
export function withKeys(keymap: Keymap, id: string, texts: readonly string[]): Keymap {
  const order = COMMANDS.findIndex((command) => command.id === id);
  const command = COMMANDS[order];
  if (command === undefined) return keymap;
  const own = buildKeymap(keymap.platform, { [id]: texts }).bindings.filter((binding) => binding.id === id);
  return {
    platform: keymap.platform,
    bindings: [...keymap.bindings.filter((b) => b.order < order), ...own, ...keymap.bindings.filter((b) => b.order > order)],
  };
}

/**
 * 录到的一次按键（按下的规范形，`strokeOf` 的候选）怎么写进文件（PLAN §4.39.4）：macOS 上 Cmd 写 `mod`、Ctrl 写
 * `ctrl`；其余平台 Ctrl 写 `mod`，但换成 Cmd 后落在 macOS 系统名单上的写 `ctrl`（Windows 上录的 `Ctrl+Tab` 同步到
 * Mac 不能成了被拒的 `cmd+tab`）；Alt、Shift、Win 照录；反斜杠写 `backslash`（键名本来就是）。
 */
export function writtenFor(steps: readonly Stroke[], platform: Platform): string {
  const seq = steps.map((step): KeyStroke => {
    if (platform === "mac") return { mod: step.meta, ctrl: step.ctrl, alt: step.alt, shift: step.shift, meta: false, key: step.key };
    if (!step.ctrl) return { mod: false, ctrl: false, alt: step.alt, shift: step.shift, meta: step.meta, key: step.key };
    const asMod: KeyStroke = { mod: true, ctrl: false, alt: step.alt, shift: step.shift, meta: step.meta, key: step.key };
    return systemTakes([asMod], "mac") === null ? asMod : { ...asMod, mod: false, ctrl: true };
  });
  return printKeys(seq);
}

/** 写回 `[keys]` 的一步：与默认相同就删掉这一行，否则写这条命令的全部键（一个键写字符串）。 */
export type KeysEdit = { readonly kind: "remove" } | { readonly kind: "set"; readonly value: string | readonly string[] };

/**
 * 把一条命令的键改成 `texts` 时怎么写文件（PLAN §4.39.4）：按本平台规范形、不计顺序与默认完全相同就 `remove`
 * （不然这条命令的键从「默认键」变成「用户写的键」，共用时谁跑会悄悄变）；否则写全部键，`[]` 是解绑。
 * 同一条命令里规范形相同的只留第一个。
 */
export function keysEdit(id: string, texts: readonly string[], platform: Platform): KeysEdit {
  const sameOf = (text: string): string | null => {
    const parsed = parseKeys(text);
    return parsed.ok ? seqText(canonical(parsed.seq, platform)) : null;
  };
  const seen = new Set<string>();
  const kept = texts.filter((text) => {
    const same = sameOf(text) ?? text;
    if (seen.has(same)) return false;
    seen.add(same);
    return true;
  });
  const defaults = new Set((defaultsFor(platform).get(id) ?? []).map((text) => sameOf(text) ?? text));
  if (seen.size === defaults.size && [...seen].every((same) => defaults.has(same))) return { kind: "remove" };
  const [only] = kept;
  return { kind: "set", value: kept.length === 1 && only !== undefined ? only : kept };
}

/**
 * 共用键的说明在哪些处境下比（PLAN §4.39.5 第 1 条的五种范围能分出的全部情形）：
 * - `overlay`：开着弹层；
 * - `pane_typing` / `pane_elsewhere`：有聚焦格，焦点在输入框 / 编辑区 / 终端里，或在别处；
 * - `no_pane_typing` / `no_pane_elsewhere`：工作区没有聚焦格，同上。
 */
export type Situation = "overlay" | "pane_typing" | "pane_elsewhere" | "no_pane_typing" | "no_pane_elsewhere";

export const SITUATIONS: readonly Situation[] = ["overlay", "pane_typing", "pane_elsewhere", "no_pane_typing", "no_pane_elsewhere"];

/** 某个处境下这个范围成立不成立（`keys/bindings.ts` 的 `KeyContext` 判断的同一套，按处境写死）。 */
export function scopeApplies(scope: Scope, situation: Situation): boolean {
  if (scope === "global") return true;
  if (situation === "overlay") return false;
  if (scope === "pane") return situation === "pane_typing" || situation === "pane_elsewhere";
  if (scope === "page") return situation === "pane_elsewhere" || situation === "no_pane_elsewhere";
  return true;
}

/** 共用一个键的另一条命令，与它在哪些处境下谁遮住谁。 */
export interface SharePeer {
  readonly id: string;
  /** 这条（被说明的）命令的范围成立，却跑了 `id` 的处境。 */
  readonly shadowedIn: readonly Situation[];
  /** `id` 的范围成立，却跑了这条命令的处境。 */
  readonly shadowsIn: readonly Situation[];
}

/**
 * 一个键的共用说明（PLAN §4.39.5「共用键」，设置页用 `t()` 拼句子）：
 * - `runs`：这条命令在它范围成立的处境里 `always` 都跑、`sometimes` 只在一部分里跑、`never` 总被遮住；
 * - `peers`：和它按同一串键（规范形相同，或一个是另一个两步键的第一步）的别的命令，命令表顺序。
 */
export interface ShareDescription {
  readonly runs: "always" | "sometimes" | "never";
  readonly peers: readonly SharePeer[];
}

/**
 * 这个键按下去时，在某个处境下认下它的是哪个键（同 `pick` / `pickSecond` 的顺序）；没人认为 null。
 * 单步键被两步键的前缀排在前面时，认下它的是那条两步键（开始等第二步，单步键的命令不跑）。
 */
function winnerFor(keymap: Keymap, steps: readonly Stroke[], situation: Situation): Binding | null {
  const applies = (binding: Binding) => scopeApplies(binding.scope, situation);
  const [first, second] = steps;
  if (first === undefined) return null;
  const firstText = strokeText(first);
  const top = keymap.bindings.filter((b) => b.steps[0] !== undefined && strokeText(b.steps[0]) === firstText && applies(b)).sort(rank)[0];
  if (top === undefined || top.steps.length === 1 || second === undefined) return top ?? null;
  return pickSecond(keymap, firstText, [second], applies);
}

/**
 * 一个键（`binding`，来自同一个 `keymap`）与别的命令共用时的说明；不共用返回 null。
 * 两步键的前缀被单步键占着时也算共用（谁排第一谁赢，另一条在那个处境下按不出来）。
 */
export function describeShare(keymap: Keymap, binding: Binding): ShareDescription | null {
  const mine = seqText(binding.steps);
  const firstOf = (b: Binding) => (b.steps[0] === undefined ? "" : strokeText(b.steps[0]));
  const related = (other: Binding): boolean => {
    if (other.id === binding.id) return false;
    const theirs = seqText(other.steps);
    if (theirs === mine) return true;
    return (other.steps.length === 1 && binding.steps.length === 2 && theirs === firstOf(binding)) || (binding.steps.length === 1 && other.steps.length === 2 && mine === firstOf(other));
  };
  const others = keymap.bindings.filter(related);
  if (others.length === 0) return null;
  const ids = [...new Set(others.map((other) => other.id))];
  // 每个处境下：我按下去跑谁、对方按下去跑谁。
  const peers = ids.map((id): SharePeer => {
    const shadowedIn: Situation[] = [];
    const shadowsIn: Situation[] = [];
    for (const situation of SITUATIONS) {
      if (scopeApplies(binding.scope, situation)) {
        const winner = winnerFor(keymap, binding.steps, situation);
        if (winner !== null && winner.id === id) shadowedIn.push(situation);
      }
      const theirs = others.filter((other) => other.id === id);
      if (theirs.some((other) => scopeApplies(other.scope, situation))) {
        const won = theirs.some((other) => winnerFor(keymap, other.steps, situation)?.id === binding.id);
        if (won) shadowsIn.push(situation);
      }
    }
    return { id, shadowedIn, shadowsIn };
  });
  const mineApplies = SITUATIONS.filter((situation) => scopeApplies(binding.scope, situation));
  const ranIn = mineApplies.filter((situation) => winnerFor(keymap, binding.steps, situation)?.id === binding.id);
  const runs = ranIn.length === mineApplies.length ? "always" : ranIn.length === 0 ? "never" : "sometimes";
  return { runs, peers };
}
