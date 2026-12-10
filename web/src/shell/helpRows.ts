// 快捷键帮助弹层的行（PLAN §4.39.6）：键位从有效键表取，说明随界面语言（存英文原句，`HelpDialog` 里 `t()`）。
// 纯函数，`helpRows.test.ts` 用 node 跑。

import { displayKeys, parseKeys, type KeySeq } from "../keymap/chord.ts";
import { commandById, fixedRow } from "../keymap/commands.ts";
import { bindingsOf, labelsOf, type Keymap } from "../keymap/resolve.ts";

export interface HelpRow {
  /** React key。 */
  id: string;
  /** 每种按法一项（`["Cmd+S", "Ctrl+S"]`），每项里两步键用空格隔开；显示成 `<kbd>`。 */
  keys: readonly string[];
  /** 英文原句。 */
  label: string;
  /** `label` 里 `{n}` 的值。 */
  n?: number;
}

/** 一组只差最后一个键名的命令合成一行（今天的写法：`Ctrl+1…8`、`Ctrl+K Ctrl+←/→/↑/↓`）。 */
interface Group {
  readonly ids: readonly string[];
  readonly label: string;
  /** 合成时最后一个键名怎么连：数字写 `1…8`，方向写 `←/→/↑/↓`。 */
  readonly join: "range" | "slash";
}

type Entry = { command: string; label?: string } | { fixed: string } | { group: Group } | { clipboard: "copy" | "paste" };

const SIDES = ["left", "right", "up", "down"] as const;

/** 帮助里的说明比命令表的长一些的，在这里另写。 */
const ENTRIES: readonly Entry[] = [
  { clipboard: "copy" },
  { clipboard: "paste" },
  { command: "new_shell_tab" },
  { command: "open_flow" },
  { command: "toggle_sidebar" },
  { command: "toggle_rail" },
  { command: "next_tab" },
  { command: "previous_tab" },
  { command: "close_tab", label: "Close the tab (a pinned tab stays; a tab with a staff member keeps its shells)" },
  { command: "split_right" },
  { command: "split_down", label: "Split the focused pane downward (the second key works with or without the modifier)" },
  { group: { ids: Array.from({ length: 8 }, (_, i) => `focus_pane_${i + 1}`), label: "Focus the first … eighth pane", join: "range" } },
  {
    group: {
      ids: SIDES.map((side) => `focus_${side}`),
      label: "Focus the pane to the left, right, above, or below (the second key works with or without the modifier)",
      join: "slash",
    },
  },
  { group: { ids: SIDES.map((side) => `move_pane_${side}`), label: "Move the focused pane there (swaps with its neighbour)", join: "slash" } },
  { fixed: "move_tab" },
  { fixed: "open_menu" },
  { command: "focus_search" },
  { command: "help", label: "Show this help" },
  { command: "save" },
  { fixed: "close_overlay" },
];

/** 把最后一步的键名换掉以前的那段显示（`Ctrl+K Ctrl+`），与最后一步的键名显示。 */
function splitLast(seq: KeySeq, keymap: Keymap): { head: string; last: string } {
  const full = displayKeys(seq, keymap.platform);
  const lastStep = seq[seq.length - 1];
  if (lastStep === undefined) return { head: full, last: "" };
  const bare = displayKeys([{ mod: false, ctrl: false, alt: false, shift: false, meta: false, key: lastStep.key }], keymap.platform);
  return full.endsWith(bare) ? { head: full.slice(0, full.length - bare.length), last: bare } : { head: full, last: "" };
}

/**
 * 几个键只差最后一个键名时合成一项（`Ctrl+1…8`、`Alt+←/→`）；不符合这个规律时 null。
 */
function combined(seqs: readonly KeySeq[], join: "range" | "slash", keymap: Keymap): string | null {
  const parts = seqs.map((seq) => splitLast(seq, keymap));
  const [first] = parts;
  if (first === undefined || parts.some((part) => part.head !== first.head || part.last === "")) return null;
  const lasts = parts.map((part) => part.last);
  return first.head + (join === "range" ? `${lasts[0]}…${lasts[lasts.length - 1]}` : lasts.join("/"));
}

/** 一组还符合原来的规律（每条恰好一个键、只差最后一个键名）时合成一行；否则 null，由调用方逐条列。 */
function groupedRow(group: Group, keymap: Keymap): HelpRow | null {
  const seqs: KeySeq[] = [];
  for (const id of group.ids) {
    const bindings = bindingsOf(keymap, id);
    const [only] = bindings;
    if (only === undefined || bindings.length !== 1) return null;
    seqs.push(only.written);
  }
  const keys = combined(seqs, group.join, keymap);
  return keys === null ? null : { id: group.ids.join(","), keys: [keys], label: group.label };
}

function commandRow(id: string, keymap: Keymap, label?: string): HelpRow | null {
  const keys = labelsOf(keymap, id);
  const command = commandById(id);
  if (keys.length === 0 || command === undefined) return null;
  return { id, keys, label: label ?? command.label, ...(command.n === undefined ? {} : { n: command.n }) };
}

function fixedSeqs(id: string): KeySeq[] {
  return (fixedRow(id)?.keys ?? []).flatMap((text) => {
    const parsed = parseKeys(text);
    return parsed.ok ? [parsed.seq] : [];
  });
}

/**
 * 帮助弹层的全部行：顺序同改之前的 `SHORTCUTS`；解绑的命令不列；三组分屏键还符合规律时各合成一行。
 * 复制粘贴的键位由调用方给（`term/clipboardKeys.ts` 的 `helpKeys`）。
 */
export function helpRows(keymap: Keymap, clipboard: { copy: string; paste: string }): HelpRow[] {
  const rows: HelpRow[] = [];
  for (const entry of ENTRIES) {
    if ("clipboard" in entry) {
      const copy = entry.clipboard === "copy";
      rows.push({
        id: copy ? "terminal_copy" : "terminal_paste",
        keys: [copy ? clipboard.copy : clipboard.paste],
        label: fixedRow(copy ? "terminal_copy" : "terminal_paste")?.label ?? "",
      });
    } else if ("fixed" in entry) {
      const seqs = fixedSeqs(entry.fixed);
      // 左右一对（`Alt+←`、`Alt+→`）照旧合成 `Alt+←/→`；`Shift+F10` 与菜单键各写一项。
      const pair = combined(seqs, "slash", keymap);
      const keys = pair !== null && seqs.length === 2 ? [pair] : seqs.map((seq) => displayKeys(seq, keymap.platform));
      rows.push({ id: entry.fixed, keys, label: fixedRow(entry.fixed)?.label ?? "" });
    } else if ("group" in entry) {
      const grouped = groupedRow(entry.group, keymap);
      if (grouped !== null) rows.push(grouped);
      else rows.push(...entry.group.ids.flatMap((id) => commandRow(id, keymap) ?? []));
    } else {
      const row = commandRow(entry.command, keymap, entry.label);
      if (row !== null) rows.push(row);
    }
  }
  return rows;
}
