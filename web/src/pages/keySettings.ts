// 设置页「Keyboard shortcuts」一节的纯函数（PLAN §4.39.7）：行与分组、搜索与两个开关、共用键与警告的句子、
// 录制框的状态。`KeysSection.tsx` 只管画；这里不碰 DOM、不 import i18n（`t` 由调用方传进来），`node --test` 直接测。

import { canonical, displayKeys, isModifierOnly, parseKeys, printKeys, seqText, strokeFromText, strokeLabel, type KeyEventLike, type Platform, type Reason, type Stroke } from "../keymap/chord.ts";
import { COMMANDS, FIXED_ROWS, commandById, type Scope } from "../keymap/commands.ts";
import {
  bindingsOf,
  builtInLabel,
  describeShare,
  MAX_KEYS_PER_COMMAND,
  refusalsOf,
  withKeys,
  writtenKeysOf,
  scopeApplies,
  SITUATIONS,
  warningsOf,
  writtenFor,
  type Binding,
  type BindingWarning,
  type KeyWarning,
  type Keymap,
  type ShareDescription,
  type Situation,
} from "../keymap/resolve.ts";

/** `t` 的形状（`i18n/I18nProvider.tsx` 的 `TFn` 能直接传进来）。 */
export type Translate = (msg: string | readonly [one: string, other: string], params?: Readonly<Record<string, string | number>>) => string;

/** 一条命令的一个键（列表里的一个 `<kbd>`）。 */
export interface KeyChip {
  readonly binding: Binding;
  /** 照写的规范化写法（`printKeys`），写回文件、React key 用。 */
  readonly written: string;
  /** 按平台的显示（`Ctrl+Shift+T`、`Cmd+K Cmd+\`）。 */
  readonly label: string;
  /** 与别的命令共用时的说明；不共用为 null。 */
  readonly shared: ShareDescription | null;
  readonly warnings: readonly KeyWarning[];
}

export interface CommandRow {
  readonly kind: "command";
  readonly id: string;
  /** 英文原句，`t(label, { n })`。 */
  readonly label: string;
  readonly n?: number;
  readonly scope: Scope;
  readonly keys: readonly KeyChip[];
  /** `[keys]` 里写了这条（写坏了也算：恢复默认就是删掉那一行）。 */
  readonly changed: boolean;
}

export interface FixedRowView {
  readonly kind: "fixed";
  readonly id: string;
  readonly label: string;
  /** 按平台的显示。 */
  readonly keys: readonly string[];
}

export type Row = CommandRow | FixedRowView;

export interface RowGroup {
  /** 范围；固定行一组。 */
  readonly scope: Scope | "fixed";
  readonly rows: readonly Row[];
}

/** 范围的分组标题（英文原句）。顺序同命令表里第一次出现的顺序。 */
export const SCOPE_TITLES: Readonly<Record<Scope | "fixed", string>> = {
  app: "Anywhere outside dialogs",
  pane: "When a pane is focused",
  global: "Always, also in dialogs",
  content: "In pages, also while typing",
  page: "In pages, outside text boxes",
  fixed: "Fixed keys",
};

/** 固定行里不是键的那一行（`wheel_zoom`）：显示「主修饰键 + 滚轮」，滚轮这个词由调用方翻译。 */
export const WHEEL_ROW = "wheel_zoom";

/** 所有命令的行（命令表顺序）。`raw` 是 `[keys]` 的原始值（`store.keys()`），看哪条改过。 */
export function commandRows(keymap: Keymap, raw: unknown): CommandRow[] {
  const table = typeof raw === "object" && raw !== null && !Array.isArray(raw) ? raw : null;
  return COMMANDS.map((command) => ({
    kind: "command",
    id: command.id,
    label: command.label,
    ...(command.n === undefined ? {} : { n: command.n }),
    scope: command.scope,
    keys: bindingsOf(keymap, command.id).map((binding) => ({
      binding,
      written: printKeys(binding.written),
      label: displayKeys(binding.written, keymap.platform),
      shared: describeShare(keymap, binding),
      warnings: warningsOf(binding.written, binding.scope, keymap.platform),
    })),
    changed: table !== null && Object.hasOwn(table, command.id),
  }));
}

/** 固定行（不能改）：复制粘贴的键由调用方按平台给（`reserved` = `clipboardChords(platform)`），其余写在命令表里。 */
export function fixedRows(platform: Platform, reserved: readonly string[]): FixedRowView[] {
  const clipboard = (letter: "c" | "v") =>
    reserved.filter((text) => text.endsWith(`+${letter}`)).map((text) => builtInLabel(text, platform));
  return FIXED_ROWS.map((row) => ({
    kind: "fixed",
    id: row.id,
    label: row.label,
    keys:
      row.id === "terminal_copy"
        ? clipboard("c")
        : row.id === "terminal_paste"
          ? clipboard("v")
          : row.keys.map((text) => builtInLabel(text, platform)),
  }));
}

export interface RowFilter {
  /** 搜索框的文字（不分大小写）。 */
  readonly query: string;
  readonly changedOnly: boolean;
  readonly sharedOnly: boolean;
}

/**
 * 这一行留不留：搜说明（当前语言与英文原句）、id、键的显示与写法（输 `ctrl+shift` 列出用到它的命令）。
 * 两个开关只留命令行（固定行不能改，也不共用）。
 */
export function rowMatches(row: Row, filter: RowFilter, t: Translate): boolean {
  if (row.kind === "fixed" && (filter.changedOnly || filter.sharedOnly)) return false;
  if (row.kind === "command") {
    if (filter.changedOnly && !row.changed) return false;
    if (filter.sharedOnly && !row.keys.some((chip) => chip.shared !== null)) return false;
  }
  const query = filter.query.trim().toLowerCase();
  if (query === "") return true;
  const n = row.kind === "command" && row.n !== undefined ? { n: row.n } : undefined;
  const english = n === undefined ? row.label : row.label.replace("{n}", String(n.n));
  const haystack = [t(row.label, n), english, row.id];
  if (row.kind === "command") {
    for (const chip of row.keys) haystack.push(chip.label, chip.written, seqText(chip.binding.steps));
  } else {
    haystack.push(...row.keys);
  }
  return haystack.some((text) => text.toLowerCase().includes(query));
}

/** 按范围分组（组内照命令表顺序），过滤后空了的组不出。 */
export function groupRows(rows: readonly Row[], filter: RowFilter, t: Translate): RowGroup[] {
  const groups: RowGroup[] = [];
  for (const scope of Object.keys(SCOPE_TITLES) as (Scope | "fixed")[]) {
    const kept = rows.filter((row) => (row.kind === "fixed" ? scope === "fixed" : row.scope === scope) && rowMatches(row, filter, t));
    if (kept.length > 0) groups.push({ scope, rows: kept });
  }
  return groups;
}

// ---- 折叠（#437） ----

/**
 * 这一节折起来时标题旁的概要：改过几条命令、几个键被多条命令共用（同一个键只算一次）。都没有时说「全是默认」。
 * 返回翻译好的片段，调用方用 ` · ` 连起来。
 */
export function keysSummary(rows: readonly CommandRow[], t: Translate): string[] {
  const changed = rows.filter((row) => row.changed).length;
  const shared = new Set(rows.flatMap((row) => row.keys.filter((chip) => chip.shared !== null).map((chip) => chip.written))).size;
  const parts: string[] = [];
  if (changed > 0) parts.push(t(["{n} command changed", "{n} commands changed"], { n: changed }));
  if (shared > 0) parts.push(t(["{n} shared key", "{n} shared keys"], { n: shared }));
  return parts.length === 0 ? [t("All default")] : parts;
}

/** 搜索框改了字之后这一节开不开：有字就展开（结果在折叠区里），清空时不动（用户自己收）。 */
export function openAfterSearch(open: boolean, query: string): boolean {
  return open || query.trim() !== "";
}

/**
 * 这一节开着没有，只记在这次会话里（不写 app.toml，#437）：离开设置页再回来、换标签页都还是那样，重载页面回到折起。
 * 帮助弹层的「Customize…」在设置页已经停在这一节时也要展开它，所以是一个能订阅的小存储，不是组件状态。
 */
let sectionOpen = false;
const sectionListeners = new Set<() => void>();

export const keysSectionOpen = {
  get: (): boolean => sectionOpen,
  set(open: boolean): void {
    if (open === sectionOpen) return;
    sectionOpen = open;
    for (const listener of sectionListeners) listener();
  },
  subscribe(listener: () => void): () => void {
    sectionListeners.add(listener);
    return () => sectionListeners.delete(listener);
  },
};

// ---- 句子 ----

/** 一组处境的说法（英文原句，调用方 `t()`）。 */
const SITUATION_PHRASES: readonly [readonly Situation[], string][] = [
  [["overlay", "pane_typing", "pane_elsewhere", "no_pane_typing", "no_pane_elsewhere"], "everywhere"],
  [["pane_typing", "pane_elsewhere", "no_pane_typing", "no_pane_elsewhere"], "while no dialog is open"],
  [["pane_typing", "pane_elsewhere"], "while a pane is focused"],
  [["no_pane_typing", "no_pane_elsewhere"], "while no pane is focused"],
  [["pane_elsewhere", "no_pane_elsewhere"], "outside text boxes and terminals"],
  [["pane_typing", "no_pane_typing"], "in text boxes and terminals"],
  [["overlay"], "while a dialog is open"],
  [["pane_typing"], "in a focused pane's terminal or a text box"],
  [["pane_elsewhere"], "while a pane is focused, outside text boxes"],
  [["no_pane_typing"], "in a text box while no pane is focused"],
  [["no_pane_elsewhere"], "while no pane is focused, outside text boxes"],
];

function sameSet(a: readonly Situation[], b: readonly Situation[]): boolean {
  return a.length === b.length && a.every((s) => b.includes(s));
}

/** 一组处境说成一句：先找整组的说法，找不到就逐个说、用「或」连起来。 */
export function situationPhrase(situations: readonly Situation[], t: Translate): string {
  const whole = SITUATION_PHRASES.find(([set]) => sameSet(set, situations));
  if (whole !== undefined) return t(whole[1]);
  const parts = SITUATIONS.filter((s) => situations.includes(s)).map((s) => {
    const one = SITUATION_PHRASES.find(([set]) => set.length === 1 && set[0] === s);
    return t(one?.[1] ?? s);
  });
  return parts.join(t(" or "));
}

function applicable(scope: Scope): Situation[] {
  return SITUATIONS.filter((situation) => scopeApplies(scope, situation));
}

/** 一条命令的说明（翻译好的）。 */
export function commandLabel(id: string, t: Translate): string {
  const command = commandById(id);
  if (command === undefined) return id;
  return t(command.label, command.n === undefined ? undefined : { n: command.n });
}

/**
 * 共用键的说明（PLAN §4.39.5「共用键」）：和谁共用，这条在哪些处境下跑、被谁遮住、遮住了谁。`scope` 是被说明的
 * 这条命令的范围。
 */
export function shareLines(share: ShareDescription, scope: Scope, t: Translate): string[] {
  const names = share.peers.map((peer) => commandLabel(peer.id, t));
  const lines = [t("Also bound to {commands}.", { commands: names.join(t(", ")) })];
  const mine = applicable(scope);
  if (share.runs === "always") {
    lines.push(t("This one runs whenever it applies."));
  } else if (share.runs === "never") {
    const winners = share.peers.filter((peer) => peer.shadowedIn.length > 0).map((peer) => commandLabel(peer.id, t));
    lines.push(
      t(["This one never runs on this key: {commands} takes it first.", "This one never runs on this key: {commands} take it first."], {
        n: winners.length,
        commands: winners.join(t(", ")),
      }),
    );
  } else {
    const lost = new Set(share.peers.flatMap((peer) => peer.shadowedIn));
    lines.push(t("This one runs {where}.", { where: situationPhrase(mine.filter((s) => !lost.has(s)), t) }));
  }
  for (const peer of share.peers) {
    const name = commandLabel(peer.id, t);
    if (peer.shadowedIn.length > 0 && share.runs !== "never") {
      lines.push(t("{command} runs instead {where}.", { command: name, where: situationPhrase(peer.shadowedIn, t) }));
    }
    if (peer.shadowsIn.length > 0) {
      const theirs = applicable(commandById(peer.id)?.scope ?? "global");
      lines.push(
        sameSet(peer.shadowsIn, theirs)
          ? t("{command} never runs on this key.", { command: name })
          : t("{command} does not run on it {where}.", { command: name, where: situationPhrase(peer.shadowsIn, t) }),
      );
    }
  }
  return lines;
}

/** 一条警告说成一句（控制字符的用途 `what` 是 `keymap/resolve.ts` 给的英文原句，也查词典）。 */
export function warningLine(warning: KeyWarning, platform: Platform, t: Translate): string {
  if (warning.kind === "system") return t("The system may take this key before crew sees it.");
  const key = strokeLabel(strokeFromText(warning.key), platform);
  switch (warning.loss) {
    case "control":
      return warning.what === null
        ? t("Programs in the terminal no longer get {key}.", { key })
        : t("Programs in the terminal no longer get {key} ({what}).", { key, what: t(warning.what) });
    case "meta":
      return t("Programs in the terminal no longer get {key} (Alt / Meta in shells and editors).", { key });
    case "altgr":
      return t("On Windows Ctrl+Alt is AltGr: characters typed with {key} no longer reach the terminal.", { key });
    case "function":
      return t("Full-screen programs in the terminal (htop, mc) no longer get {key}.", { key });
  }
}

/** 一条原因（`keymap/` 给的英文模板）。 */
export function reasonLine(reason: Reason, t: Translate): string {
  return t(reason.text, reason.values);
}

/** 一行里各键的警告，去重（同一句只说一次）。 */
export function rowWarnings(row: CommandRow, platform: Platform, t: Translate): string[] {
  return [...new Set(row.keys.flatMap((chip) => chip.warnings.map((warning) => warningLine(warning, platform, t))))];
}

export type { BindingWarning };

// ---- 录制框 ----

/** 录制框的状态：已录的步（最多两步）与正按着、还没按出键的修饰键。 */
export interface Recording {
  readonly steps: readonly Stroke[];
  readonly held: Stroke | null;
}

export const EMPTY_RECORDING: Recording = { steps: [], held: null };

/**
 * 录制框收下一次按键（`keymap/recording.ts` 转来）：只按了修饰键就记成「正按着」；有候选时录第一个能写成键的
 * （带修饰键时只认美式键名：德语 `Ctrl+#` 的第一个候选是 `#`，录第二个 `backslash`），第三下从头录。
 * 输入法组字中没有候选，不变。
 */
export function recordKey(state: Recording, candidates: readonly Stroke[], event: KeyEventLike, platform: Platform): Recording {
  if (candidates.length === 0) {
    if (!isModifierOnly(event)) return state;
    const held = { ctrl: event.ctrlKey, alt: event.altKey, shift: event.shiftKey, meta: event.metaKey, key: "" };
    return { steps: state.steps, held };
  }
  // 按住不放时的自动重复：不是又按了一下（不然按住 Ctrl+Alt+W 稍久就录成两步，architect 评审 P1-1）。
  if (event.repeat === true) return state;
  const stroke = candidates.find((candidate) => parseKeys(writtenFor([candidate], platform)).ok);
  if (stroke === undefined) return { steps: state.steps, held: null };
  return { steps: state.steps.length >= 2 ? [stroke] : [...state.steps, stroke], held: null };
}

/**
 * 松开一个键：「正按着」按 keyup 事件上还按着的修饰键重算（按住 Ctrl+Shift 松开 Shift，还显示 `Ctrl+…`），
 * 一个都没了才清空。
 */
export function releaseKey(state: Recording, event: Pick<KeyEventLike, "ctrlKey" | "altKey" | "shiftKey" | "metaKey">): Recording {
  if (state.held === null) return state;
  const held = { ctrl: event.ctrlKey, alt: event.altKey, shift: event.shiftKey, meta: event.metaKey, key: "" };
  return { steps: state.steps, held: held.ctrl || held.alt || held.shift || held.meta ? held : null };
}

/** 录制框里显示的文字：已录的步，加上正按着的修饰键（`Ctrl+Shift+…`）。 */
export function recordingLabel(state: Recording, platform: Platform): string[] {
  const parts = state.steps.map((step) => strokeLabel(step, platform));
  if (state.held !== null) {
    const mods = strokeLabel({ ...state.held, key: "x" }, platform).slice(0, -1);
    if (mods !== "") parts.push(`${mods}…`);
  }
  return parts;
}

/** 录到的键的写法（写回文件用）；还没录到为 null。 */
export function recordedText(state: Recording, platform: Platform): string | null {
  return state.steps.length === 0 ? null : writtenFor(state.steps, platform);
}

/** 这条命令已经有这个键（规范形相同）。 */
export function alreadyHas(keymap: Keymap, id: string, text: string): boolean {
  const parsed = parseKeys(text);
  if (!parsed.ok) return false;
  const same = seqText(canonical(parsed.seq, keymap.platform));
  return bindingsOf(keymap, id).some((binding) => seqText(binding.steps) === same);
}

/** 录到的键能不能存、和谁共用、丢了终端的什么（录制框显示的几段句子，都已翻译）。 */
export interface RecordedCheck {
  /** 不能存的原因；空 = 能存（共用、警告都不挡）。 */
  readonly refusals: readonly string[];
  readonly shared: readonly string[];
  readonly warnings: readonly string[];
}

/**
 * 录到的键（`text`，`recordedText` 的写法）给命令 `id` 时的检查（PLAN §4.39.7）：按「只改了这一条」的键表算共用
 * （手改文件时随键表刷新）。拒绝的有：写法 / 范围 / 固定行 / 系统键（`refusalsOf`，`reserved` 是本平台终端复制
 * 粘贴的键）、这条命令已经有这个键、已经有 `MAX_KEYS_PER_COMMAND` 个键（存下去整条会成坏值、退回默认）。
 */
export function checkRecorded(keymap: Keymap, id: string, text: string, reserved: readonly string[], t: Translate): RecordedCheck {
  const scope = commandById(id)?.scope ?? "global";
  const platform = keymap.platform;
  const parsed = parseKeys(text);
  if (!parsed.ok) return { refusals: [reasonLine(parsed.reason, t)], shared: [], warnings: [] };
  const refusals = refusalsOf(parsed.seq, scope, platform, reserved).map((reason) => reasonLine(reason, t));
  const current = writtenKeysOf(keymap, id);
  if (alreadyHas(keymap, id, text)) {
    refusals.push(t("This command already has this key."));
  } else if (current.length >= MAX_KEYS_PER_COMMAND) {
    refusals.push(t("At most {n} keys per command", { n: String(MAX_KEYS_PER_COMMAND) }));
  }
  const same = seqText(canonical(parsed.seq, platform));
  const next = withKeys(keymap, id, [...current, text]);
  const binding = next.bindings.find((b) => b.id === id && seqText(b.steps) === same);
  const share = binding === undefined ? null : describeShare(next, binding);
  return {
    refusals,
    shared: share === null ? [] : shareLines(share, scope, t),
    warnings: warningsOf(parsed.seq, scope, platform).map((warning) => warningLine(warning, platform, t)),
  };
}
