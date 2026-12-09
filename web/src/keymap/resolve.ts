// 有效键表与「一次按键此刻跑哪条」（PLAN §4.39.5）。纯函数，分发（`keys/`）与以后的设置页共用。
//
// KB1 只有默认键；`buildKeymap` 的 `overrides` 是给 KB2 的 `[keys]` 用的入口（它先在前面做校验、报坏值），
// 这里只管把写法变成键表、按四条顺序挑命令。

import {
  ariaKeys,
  canonical,
  displayKeys,
  isFunctionKey,
  isPrintable,
  parseKeys,
  resolveStroke,
  strokeFromText,
  strokeText,
  withoutModifiersOf,
  type KeySeq,
  type Platform,
  type Stroke,
} from "./chord.ts";
import { COMMANDS, FIXED_ROWS, defaultsFor, parsedOrThrow, phaseOf, systemTakes, type Phase, type Scope } from "./commands.ts";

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
    for (const text of texts) {
      const parsed = own === undefined ? { ok: true as const, seq: parsedOrThrow(text) } : parseKeys(text);
      if (!parsed.ok) continue;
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

/** 固定行占用的键（不含终端复制粘贴：那几个按平台由 `term/clipboardKeys.ts` 推出，KB2 由调用方传进来）。 */
function fixedStrokes(platform: Platform): Set<string> {
  const out = new Set<string>();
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
export function refusalsOf(seq: KeySeq, scope: Scope, platform: Platform): string[] {
  const reasons: string[] = [];
  const resolved = seq.map((stroke) => resolveStroke(stroke, platform));
  const capture = phaseOf(scope) === "capture";
  for (const stroke of resolved) {
    const bare = !stroke.ctrl && !stroke.alt && !stroke.meta;
    if (bare && (stroke.key === "escape" || stroke.key === "tab" || stroke.key === "enter")) {
      reasons.push("Esc, Tab and Enter without Ctrl, Alt or Cmd belong to dialogs and focus");
    }
  }
  const [first] = resolved;
  if (first !== undefined) {
    const bare = !first.ctrl && !first.alt && !first.meta;
    if ((capture || scope === "content") && bare && !isFunctionKey(first.key)) {
      reasons.push("This command also runs in terminals and text boxes: the key needs Ctrl, Alt, Cmd or a function key");
    }
    if (scope === "page" && bare && !isPrintable(first.key) && !isFunctionKey(first.key)) {
      reasons.push("Lists, buttons and scrolling use this key: add Ctrl, Alt or Cmd");
    }
    if (fixedStrokes(platform).has(strokeText(first))) reasons.push("A fixed key uses this key");
  }
  if (resolved.length > 1 && !capture) reasons.push("Only commands that work in terminals take two-step keys");
  if (systemTakes(seq, platform) === "refuse") reasons.push("The system takes this key before crew sees it");
  return reasons;
}
