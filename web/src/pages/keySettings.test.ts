// 设置页「Keyboard shortcuts」一节的纯函数（PLAN §4.39.7）：分组、搜索与开关、共用键与警告的句子、录制框。

import assert from "node:assert/strict";
import { test } from "node:test";
import { strokeOf, type KeyEventLike } from "../keymap/chord.ts";
import { buildKeymap, resolveKeymap, withKeys } from "../keymap/resolve.ts";
import { clipboardChords } from "../term/clipboardKeys.ts";
import {
  checkRecorded,
  commandRows,
  EMPTY_RECORDING,
  fixedRows,
  groupRows,
  keysSectionOpen,
  keysSummary,
  openAfterSearch,
  recordedText,
  recordingLabel,
  recordKey,
  releaseKey,
  rowWarnings,
  shareLines,
  type CommandRow,
  type Recording,
  type Row,
  type RowFilter,
  type Translate,
} from "./keySettings.ts";

/** 不翻译，只填占位符。 */
const t: Translate = (msg, params) => (typeof msg === "string" ? msg : params?.n === 1 ? msg[0] : msg[1]).replace(/\{(\w+)\}/gu, (whole, name: string) => String(params?.[name] ?? whole));

const ALL: RowFilter = { query: "", changedOnly: false, sharedOnly: false };

function rowsOf(raw: unknown, platform: "linux" | "mac" | "windows" = "linux"): Row[] {
  const { keymap } = resolveKeymap(raw, platform, clipboardChords(platform));
  return [...commandRows(keymap, raw), ...fixedRows(platform, clipboardChords(platform))];
}

function ids(raw: unknown, filter: Partial<RowFilter>, platform: "linux" | "mac" | "windows" = "linux"): string[] {
  return groupRows(rowsOf(raw, platform), { ...ALL, ...filter }, t).flatMap((group) => group.rows.map((row) => row.id));
}

function ev(over: Partial<KeyEventLike>): KeyEventLike {
  return { key: "", code: "", ctrlKey: false, metaKey: false, altKey: false, shiftKey: false, ...over };
}

test("the list groups commands by scope and finds them by label, id or key", () => {
  const groups = groupRows(rowsOf(undefined), ALL, t);
  assert.deepEqual(
    groups.map((group) => group.scope),
    ["app", "pane", "global", "content", "page", "fixed"],
  );
  assert.deepEqual(groups[0]?.rows.map((row) => row.id), ["new_shell_tab", "open_flow", "toggle_sidebar", "toggle_rail"]);
  // 固定行按平台给键：Linux 的复制是 Ctrl+Shift+C，Windows 两种都算。
  const copy = (platform: "linux" | "windows") => rowsOf(undefined, platform).find((row) => row.id === "terminal_copy")?.keys;
  assert.deepEqual(copy("linux"), ["Ctrl+Shift+C"]);
  assert.deepEqual(copy("windows"), ["Ctrl+C", "Ctrl+Shift+C"]);
  // 搜说明、id、键的显示与写法；不分大小写；数字命令按填好的说明搜。
  assert.deepEqual(ids(undefined, { query: "team flow" }), ["open_flow"]);
  assert.deepEqual(ids(undefined, { query: "FOCUS_PANE_3" }), ["focus_pane_3"]);
  assert.deepEqual(ids(undefined, { query: "focus pane 8" }), ["focus_pane_8"]);
  assert.deepEqual(ids(undefined, { query: "ctrl+shift" }), ["new_shell_tab", "open_flow", "toggle_sidebar", "previous_tab", "close_tab", "zoom_in", "zoom_out", "terminal_copy", "terminal_paste"]);
  assert.deepEqual(ids(undefined, { query: "mod+k" }), ["split_down", "focus_left", "focus_right", "focus_up", "focus_down"]);
  // macOS 上显示 Cmd，按写法 `ctrl+tab` 也搜得到。
  assert.deepEqual(ids(undefined, { query: "cmd+shift+t" }, "mac"), ["new_shell_tab"]);
  assert.deepEqual(ids(undefined, { query: "cmd+shift+b" }, "mac"), ["toggle_sidebar"]);
  assert.deepEqual(ids({ toggle_sidebar: "mod+shift+y" }, { query: "ctrl+shift+b" }), []);
  assert.deepEqual(ids({ toggle_sidebar: "mod+shift+y" }, { query: "ctrl+shift+y" }), ["toggle_sidebar"]);
  assert.deepEqual(ids(undefined, { query: "ctrl+alt+b" }), ["toggle_rail"]);
  assert.deepEqual(ids({ toggle_rail: "ctrl+alt+y" }, { query: "ctrl+alt+y" }), ["toggle_rail"]);
  // 按当前语言的说明也搜（这里的 t 把它换成别的话）。
  const zh: Translate = (msg, params) => (msg === "Open the team flow" ? "打开协作图" : t(msg, params)); // i18n-allow
  const rows = rowsOf(undefined);
  assert.deepEqual(
    groupRows(rows, { ...ALL, query: "协作图" }, zh).flatMap((group) => group.rows.map((row) => row.id)), // i18n-allow
    ["open_flow"],
  );
});

test("changed only and shared keys only keep the matching commands", () => {
  const raw = { new_shell_tab: "mod+shift+g", focus_pane_8: [], help: "ctrl+" };
  // 写了的都算改过（解绑、写坏的也算：恢复默认就是删掉那一行）；固定行不出。
  assert.deepEqual(ids(raw, { changedOnly: true }), ["new_shell_tab", "focus_pane_8", "help"]);
  // 共用键：两条都出。
  assert.deepEqual(ids(raw, { sharedOnly: true }), ["new_shell_tab", "open_flow"]);
  assert.deepEqual(ids(raw, { sharedOnly: true, changedOnly: true }), ["new_shell_tab"]);
  // 默认表没有共用键。
  assert.deepEqual(ids(undefined, { sharedOnly: true }), []);
  const row = rowsOf(raw).find((r) => r.id === "focus_pane_8") as CommandRow;
  assert.deepEqual(row.keys, []);
});

test("a shared key is explained with who runs where", () => {
  // 用户写的 Ctrl+Shift+G 给新标签页：同为应用范围，用户写的先跑，协作图在这个键上永远不跑。
  const shared = (raw: unknown, id: string) => {
    const row = rowsOf(raw).find((r) => r.id === id) as CommandRow;
    const chip = row.keys.find((k) => k.shared !== null);
    assert.ok(chip?.shared, id);
    return shareLines(chip.shared, row.scope, t);
  };
  assert.deepEqual(shared({ new_shell_tab: "mod+shift+g" }, "new_shell_tab"), [
    "Also bound to Open the team flow.",
    "This one runs whenever it applies.",
    "Open the team flow never runs on this key.",
  ]);
  assert.deepEqual(shared({ new_shell_tab: "mod+shift+g" }, "open_flow"), [
    "Also bound to New tab with a shell.",
    "This one never runs on this key: New tab with a shell takes it first.",
  ]);
  // 范围不同（PLAN §4.39.5 第 1 条的例子）：用户把关标签页（格子）录成新标签页的默认键，有聚焦格时关标签页，
  // 没有聚焦格时新标签页跑。
  assert.deepEqual(shared({ close_tab: "mod+shift+t" }, "new_shell_tab"), [
    "Also bound to Close the tab.",
    "This one runs while no pane is focused.",
    "Close the tab runs instead while a pane is focused.",
  ]);
});

test("terminal warnings and system warnings are shown once per row", () => {
  const row = rowsOf({ close_tab: ["ctrl+w", "ctrl+alt+w", "alt+w"] }, "windows").find((r) => r.id === "close_tab") as CommandRow;
  assert.deepEqual(rowWarnings(row, "windows", t), [
    "Programs in the terminal no longer get Ctrl+W (delete a word).",
    "On Windows Ctrl+Alt is AltGr: characters typed with Ctrl+Alt+W no longer reach the terminal.",
    "Programs in the terminal no longer get Alt+W (Alt / Meta in shells and editors).",
  ]);
  const meta = rowsOf({ help: "meta+f1" }, "linux").find((r) => r.id === "help") as CommandRow;
  assert.deepEqual(rowWarnings(meta, "linux", t), ["The system may take this key before crew sees it."]);
  // 冒泡阶段的命令不拦终端：没有终端警告。
  const save = rowsOf({ save: "ctrl+w" }, "linux").find((r) => r.id === "save") as CommandRow;
  assert.deepEqual(rowWarnings(save, "linux", t), []);
});

test("a recorded key takes the first candidate that can be written and a third key starts over", () => {
  const press = (state: Recording, over: Partial<KeyEventLike>, platform: "linux" | "mac" = "linux") => {
    const event = ev(over);
    return recordKey(state, strokeOf(event), event, platform);
  };
  // 只按着修饰键：显示正按着的，不算一步。
  let state = press(EMPTY_RECORDING, { key: "Control", code: "ControlLeft", ctrlKey: true });
  assert.deepEqual(recordingLabel(state, "linux"), ["Ctrl+…"]);
  assert.equal(recordedText(state, "linux"), null);
  state = press(state, { key: "k", code: "KeyK", ctrlKey: true });
  state = press(state, { key: "\\", code: "Backslash", ctrlKey: true });
  assert.deepEqual(recordingLabel(state, "linux"), ["Ctrl+K", "Ctrl+\\"]);
  assert.equal(recordedText(state, "linux"), "mod+k mod+backslash");
  // 第三下从头录。
  state = press(state, { key: "F6", code: "F6" });
  assert.equal(recordedText(state, "linux"), "f6");
  // 德语键盘的 Ctrl+#（物理位置是美式的 \）：`#` 带修饰键写不出来，录成 backslash。
  assert.equal(recordedText(press(EMPTY_RECORDING, { key: "#", code: "Backslash", ctrlKey: true }), "linux"), "mod+backslash");
  // US 键盘 Ctrl+Shift+/ 按出 `?`：录成 `/`。
  assert.equal(recordedText(press(EMPTY_RECORDING, { key: "?", code: "Slash", ctrlKey: true, shiftKey: true }), "linux"), "mod+shift+/");
  // 北欧键盘 `-` 位置上的 `+`：按输入的字符录（与分发同一个候选顺序）。
  assert.equal(recordedText(press(EMPTY_RECORDING, { key: "+", code: "Minus", ctrlKey: true }), "linux"), "mod+plus");
  // AZERTY 上写着 A 的键（物理 Q）：按美式键位录。
  assert.equal(recordedText(press(EMPTY_RECORDING, { key: "a", code: "KeyQ", ctrlKey: true }), "linux"), "ctrl+q");
  // 不带修饰键的字符按输入的字符（`?` 不写 Shift）；macOS 上 Cmd 写 mod。
  assert.equal(recordedText(press(EMPTY_RECORDING, { key: "?", code: "Slash", shiftKey: true }), "linux"), "?");
  assert.equal(recordedText(press(EMPTY_RECORDING, { key: "t", code: "KeyT", metaKey: true, shiftKey: true }, "mac"), "mac"), "mod+shift+t");
  // 输入法组字中：不变。
  assert.equal(press(state, { key: "Process", code: "KeyA", isComposing: true }), state);
});

test("a recorded key is explained against the keymap with only that command changed", () => {
  const { keymap } = resolveKeymap(undefined, "linux", clipboardChords("linux"));
  const next = withKeys(keymap, "close_tab", ["mod+shift+w", "mod+shift+t"]);
  const row = commandRows(next, { close_tab: ["mod+shift+w", "mod+shift+t"] }).find((r) => r.id === "close_tab") as CommandRow;
  const chip = row.keys.find((k) => k.written === "mod+shift+t");
  assert.ok(chip?.shared);
  assert.deepEqual(shareLines(chip.shared, row.scope, t), [
    "Also bound to New tab with a shell.",
    "This one runs whenever it applies.",
    "New tab with a shell does not run on it while a pane is focused.",
  ]);
});

test("holding a key down records it once and releasing a modifier keeps the others", () => {
  const press = (state: Recording, over: Partial<KeyEventLike>) => {
    const event = ev(over);
    return recordKey(state, strokeOf(event), event, "linux");
  };
  // 按住 Ctrl+Alt+W：后面的 keydown 带 repeat，不加步。
  let state = press(EMPTY_RECORDING, { key: "w", code: "KeyW", ctrlKey: true, altKey: true });
  for (let i = 0; i < 5; i++) state = press(state, { key: "w", code: "KeyW", ctrlKey: true, altKey: true, repeat: true });
  assert.deepEqual(recordingLabel(state, "linux"), ["Ctrl+Alt+W"]);
  // 只按修饰键的重复照收（只刷新「正按着」）。
  state = press(EMPTY_RECORDING, { key: "Control", code: "ControlLeft", ctrlKey: true });
  state = press(state, { key: "Shift", code: "ShiftLeft", ctrlKey: true, shiftKey: true, repeat: true });
  assert.deepEqual(recordingLabel(state, "linux"), ["Ctrl+Shift+…"]);
  // 松开 Shift 还按着 Ctrl：显示 Ctrl+…；全松开才清空。
  state = releaseKey(state, { ctrlKey: true, altKey: false, shiftKey: false, metaKey: false });
  assert.deepEqual(recordingLabel(state, "linux"), ["Ctrl+…"]);
  state = releaseKey(state, { ctrlKey: false, altKey: false, shiftKey: false, metaKey: false });
  assert.deepEqual(recordingLabel(state, "linux"), []);
});

test("the recorder refuses keys that cannot be saved and still allows a shared key", () => {
  const keymapOf = (platform: "linux" | "windows") => resolveKeymap(undefined, platform, clipboardChords(platform)).keymap;
  // Windows 上 Ctrl+C 是终端复制（固定行）：拒绝；Linux 上不是。
  assert.deepEqual(checkRecorded(keymapOf("windows"), "close_tab", "mod+c", clipboardChords("windows"), t).refusals, ["A fixed key uses this key"]);
  assert.deepEqual(checkRecorded(keymapOf("linux"), "close_tab", "mod+c", clipboardChords("linux"), t).refusals, []);
  // 已经有这个键。
  assert.deepEqual(checkRecorded(keymapOf("linux"), "close_tab", "ctrl+shift+w", clipboardChords("linux"), t).refusals, ["This command already has this key."]);
  // 已经有 8 个键：第 9 个存下去整条成坏值，录制框先拦。
  const eight = buildKeymap("linux", { close_tab: ["f1", "f2", "f3", "f4", "f5", "f6", "f7", "f8"].map((f) => `mod+${f}`) });
  assert.deepEqual(checkRecorded(eight, "close_tab", "mod+f9", [], t).refusals, ["At most 8 keys per command"]);
  // 共用、终端警告不挡保存。
  const shared = checkRecorded(keymapOf("linux"), "new_shell_tab", "mod+shift+g", clipboardChords("linux"), t);
  assert.deepEqual(shared.refusals, []);
  assert.equal(shared.shared[0], "Also bound to Open the team flow.");
  const warned = checkRecorded(keymapOf("linux"), "focus_pane_3", "mod+r", clipboardChords("linux"), t);
  assert.deepEqual([warned.refusals, warned.warnings], [[], ["Programs in the terminal no longer get Ctrl+R (reverse search)."]]);
  // 写法错：原因照查词典。
  assert.deepEqual(checkRecorded(keymapOf("linux"), "help", "ctrl+", [], t).refusals, ['"ctrl+" has no key after +: write plus for the + key']);
});

test("the shortcuts section starts folded, opens for a search and sums changed and shared keys", () => {
  // 会话内记住、默认折起：订阅的人在变化时收到通知，设成同样的值不通知。
  assert.equal(keysSectionOpen.get(), false);
  let calls = 0;
  const stop = keysSectionOpen.subscribe(() => calls++);
  keysSectionOpen.set(true);
  keysSectionOpen.set(true);
  assert.equal(keysSectionOpen.get(), true);
  keysSectionOpen.set(false);
  assert.equal(calls, 2);
  stop();
  keysSectionOpen.set(true);
  assert.equal(calls, 2);
  keysSectionOpen.set(false);
  // 搜索框有字就展开；只有空白不算；清空不替用户收起。
  assert.equal(openAfterSearch(false, "ctrl"), true);
  assert.equal(openAfterSearch(false, "  "), false);
  assert.equal(openAfterSearch(true, ""), true);
  // 概要：默认表没有改动、没有共用键；同一个共用键在两条命令上只算一个。
  const commands = (raw: unknown) => rowsOf(raw).filter((row): row is CommandRow => row.kind === "command");
  assert.deepEqual(keysSummary(commands(undefined), t), ["All default"]);
  assert.deepEqual(keysSummary(commands({ new_shell_tab: "mod+shift+g" }), t), ["1 command changed", "1 shared key"]);
  assert.deepEqual(keysSummary(commands({ new_shell_tab: "mod+shift+g", toggle_rail: "mod+shift+g", focus_pane_8: [] }), t), ["3 commands changed", "1 shared key"]);
  assert.deepEqual(keysSummary(commands({ focus_pane_8: [] }), t), ["1 command changed"]);
});
