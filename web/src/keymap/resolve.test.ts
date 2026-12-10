// 有效键表：默认表按平台自洽、改键与解绑、共用键的四条顺序、范围对键的限制（PLAN §4.39.5）。

import assert from "node:assert/strict";
import { test } from "node:test";
import { canonical, parseKeys, reasonText, seqText, strokeFromText, type KeySeq, type Platform } from "./chord.ts";
import { COMMANDS, defaultsFor, systemTakes, type Scope } from "./commands.ts";
import { clipboardChords } from "../term/clipboardKeys.ts";
import {
  buildKeymap,
  defaultKeymap,
  describeShare,
  labelsOf,
  pick,
  pickSecond,
  refusalsOf,
  resolveKeymap,
  warningsOf,
  keysEdit,
  withKeys,
  writtenFor,
  type Binding,
  type KeyReason,
  type Keymap,
  type Picked,
} from "./resolve.ts";

const PLATFORMS: readonly Platform[] = ["mac", "windows", "linux"];

/** 一条坏值原因的英文全文：`写的键: 原因`。 */
function flat(entry: KeyReason): string {
  const text = reasonText(entry.reason);
  return entry.written === null ? text : `${entry.written}: ${text}`;
}

function seq(text: string): KeySeq {
  const parsed = parseKeys(text);
  if (!parsed.ok) throw new Error(`${text}: ${reasonText(parsed.reason)}`);
  return parsed.seq;
}

/** 按一个键（写法）此刻跑哪条：`scopes` 是此刻成立的范围。 */
function picked(keymap: Keymap, text: string, scopes: readonly Scope[]): Picked | null {
  return pick(keymap, canonical(seq(text), keymap.platform), (b: Binding) => scopes.includes(b.scope));
}

function ran(keymap: Keymap, text: string, scopes: readonly Scope[]): string | null {
  const result = picked(keymap, text, scopes);
  return result === null ? null : result.kind === "run" ? result.binding.id : `wait ${result.prefix}`;
}

const ALL: readonly Scope[] = ["global", "app", "pane", "page", "content"];

test("the default keymap has no conflicts on any platform", () => {
  for (const platform of PLATFORMS) {
    const keymap = defaultKeymap(platform);
    const seen = new Map<string, string>();
    for (const binding of keymap.bindings) {
      const text = seqText(binding.steps);
      assert.equal(seen.get(text), undefined, `${platform}: ${text} is bound to ${seen.get(text)} and ${binding.id}`);
      seen.set(text, binding.id);
    }
    // 单步键不与两步键的前缀撞。
    for (const binding of keymap.bindings.filter((b) => b.steps.length === 2)) {
      const prefix = seqText(binding.steps.slice(0, 1));
      assert.equal(seen.get(prefix), undefined, `${platform}: ${prefix} is both a key and the prefix of ${binding.id}`);
    }
  }
});

test("the default keymap passes its own validation on every platform", () => {
  for (const platform of PLATFORMS) {
    const defaults = defaultsFor(platform);
    for (const command of COMMANDS) {
      const keys = defaults.get(command.id) ?? [];
      assert.ok(keys.length > 0, `${platform}: ${command.id} has no default key`);
      for (const text of keys) {
        const parsed = parseKeys(text);
        assert.ok(parsed.ok, `${platform}: ${command.id} = ${text}`);
        if (!parsed.ok) continue;
        assert.deepEqual(refusalsOf(parsed.seq, command.scope, platform, clipboardChords(platform)), [], `${platform}: ${command.id} = ${text}`);
        assert.equal(systemTakes(parsed.seq, platform), null, `${platform}: ${command.id} = ${text}`);
      }
    }
  }
  // 按平台去掉系统键（Windows / Linux 的 `meta+s`）与规范形重复的（macOS 上 `meta+s` 就是 `mod+s`，
  // 其余平台 `ctrl+s` 就是 `mod+s`）。
  assert.deepEqual(defaultsFor("mac").get("save"), ["mod+s", "ctrl+s"]);
  assert.deepEqual(defaultsFor("windows").get("save"), ["mod+s"]);
  assert.deepEqual(defaultsFor("linux").get("save"), ["mod+s"]);
  assert.deepEqual(labelsOf(defaultKeymap("mac"), "save"), ["Cmd+S", "Ctrl+S"]);
  assert.deepEqual(labelsOf(defaultKeymap("linux"), "save"), ["Ctrl+S"]);
});

test("a user entry replaces the defaults and an empty list unbinds", () => {
  const keymap = buildKeymap("linux", { close_tab: ["mod+shift+w", "mod+alt+w"], focus_pane_8: [], split_right: ["mod+alt+backslash"] });
  assert.deepEqual(labelsOf(keymap, "close_tab"), ["Ctrl+Shift+W", "Ctrl+Alt+W"]);
  assert.ok(keymap.bindings.filter((b) => b.id === "close_tab").every((b) => b.user));
  assert.deepEqual(labelsOf(keymap, "focus_pane_8"), []);
  assert.deepEqual(labelsOf(keymap, "split_right"), ["Ctrl+Alt+\\"]);
  assert.equal(ran(keymap, "ctrl+backslash", ALL), null);
  // 同一条命令里规范形相同的键只留第一个：`mod+t` 与 `ctrl+t` 在 Linux 上是同一个键，在 macOS 上不是。
  assert.deepEqual(labelsOf(buildKeymap("linux", { new_shell_tab: ["mod+t", "ctrl+t"] }), "new_shell_tab"), ["Ctrl+T"]);
  assert.deepEqual(labelsOf(buildKeymap("mac", { new_shell_tab: ["mod+t", "ctrl+t"] }), "new_shell_tab"), ["Cmd+T", "Ctrl+T"]);
  // 没写的照用默认。
  assert.deepEqual(labelsOf(keymap, "focus_pane_7"), ["Ctrl+7"]);
  assert.equal(keymap.bindings.find((b) => b.id === "focus_pane_7")?.user, false);
});

test("a shared key runs only commands whose scope applies", () => {
  const keymap = buildKeymap("linux", { close_tab: ["mod+shift+t"] });
  assert.equal(ran(keymap, "ctrl+shift+t", ["global", "app", "pane"]), "close_tab");
  assert.equal(ran(keymap, "ctrl+shift+t", ["global", "app"]), "new_shell_tab");
  assert.equal(ran(keymap, "ctrl+shift+t", ["global"]), null);
});

test("capture-phase commands beat bubble-phase commands on a shared key", () => {
  // `save`（内容，冒泡阶段）的用户键也排在捕获阶段的默认键后面。
  const keymap = buildKeymap("linux", { save: ["mod+shift+t"] });
  assert.equal(ran(keymap, "ctrl+shift+t", ALL), "new_shell_tab");
  assert.equal(ran(keymap, "ctrl+shift+t", ["content"]), "save");
});

test("a user key beats a default and then the earlier command in the table wins", () => {
  // 同为应用范围：用户写的先于默认。
  const user = buildKeymap("linux", { new_shell_tab: ["mod+shift+g"] });
  assert.equal(ran(user, "ctrl+shift+g", ALL), "new_shell_tab");
  const userLater = buildKeymap("linux", { open_flow: ["mod+shift+t"] });
  assert.equal(ran(userLater, "ctrl+shift+t", ALL), "open_flow");
  // 两条都是用户写的：命令表靠前的赢（new_shell_tab 在 open_flow 前面），与写的先后无关。
  const both = buildKeymap("linux", { open_flow: ["mod+alt+n"], new_shell_tab: ["mod+alt+n"] });
  assert.equal(ran(both, "ctrl+alt+n", ALL), "new_shell_tab");
});

test("a single key and a chord that starts with it follow the same order", () => {
  // 用户把 mod+k 绑给 close_tab：用户键排第一，立即执行，不等第二步。
  const single = buildKeymap("linux", { close_tab: ["mod+k"] });
  assert.equal(ran(single, "ctrl+k", ALL), "close_tab");
  // 单步键是默认、两步键是用户写的：两步键排第一，开始等。
  const chord = buildKeymap("linux", { close_tab: ["mod+backslash mod+w"] });
  assert.equal(ran(chord, "ctrl+backslash", ALL), "wait ctrl+backslash");
  const second = pickSecond(chord, "ctrl+backslash", [strokeFromText("w")], () => true);
  assert.equal(second?.id, "close_tab");
  // 两步键的范围不成立时，单步键照常立即执行。
  const scoped = buildKeymap("linux", { close_tab: ["mod+shift+t x"] });
  assert.equal(ran(scoped, "ctrl+shift+t", ["global", "app"]), "new_shell_tab");
  assert.equal(ran(scoped, "ctrl+shift+t", ALL), "wait ctrl+shift+t");
});

test("on AZERTY the code candidate wins only when a command takes it", () => {
  // 写着 W 的键 code 是 KeyZ：候选 [ctrl+shift+z, ctrl+shift+w]。
  const azerty = [strokeFromText("ctrl+shift+z"), strokeFromText("ctrl+shift+w")];
  const all = (b: Binding) => ALL.includes(b.scope);
  const plain = pick(defaultKeymap("linux"), azerty, all);
  assert.equal(plain?.kind === "run" ? plain.binding.id : null, "close_tab");
  const taken = pick(buildKeymap("linux", { open_flow: ["mod+shift+z"] }), azerty, all);
  assert.equal(taken?.kind === "run" ? taken.binding.id : null, "open_flow");
});

test("capture-phase and content commands need ctrl, alt, meta or a function key", () => {
  for (const scope of ["global", "app", "pane", "content"] as const) {
    assert.ok(refusalsOf(seq("s"), scope, "linux", []).length > 0, scope);
    assert.ok(refusalsOf(seq("shift+left"), scope, "linux", []).length > 0, scope);
    assert.deepEqual(refusalsOf(seq("f6"), scope, "linux", []), [], scope);
    assert.deepEqual(refusalsOf(seq("alt+s"), scope, "linux", []), [], scope);
  }
  // 不带修饰键的 Esc / Tab / Enter 什么范围都不行。
  for (const key of ["escape", "tab", "enter", "shift+tab"]) assert.ok(refusalsOf(seq(key), "page", "linux", []).length > 0, key);
});

test("page commands refuse unmodified named keys", () => {
  for (const key of ["left", "space", "pageup", "home", "backspace", "delete", "insert", "contextmenu"]) {
    assert.ok(refusalsOf(seq(key), "page", "linux", []).length > 0, key);
  }
  for (const key of ["?", "/", "f1", "ctrl+left"]) assert.deepEqual(refusalsOf(seq(key), "page", "linux", []), [], key);
});

test("only capture-phase commands take chords", () => {
  assert.deepEqual(refusalsOf(seq("mod+k mod+s"), "pane", "linux", []), []);
  assert.ok(refusalsOf(seq("mod+k mod+s"), "content", "linux", []).length > 0);
  assert.ok(refusalsOf(seq("mod+k ?"), "page", "linux", []).length > 0);
});

test("keys the system takes are refused or warned per platform", () => {
  const take = (text: string, platform: Platform) => systemTakes(seq(text), platform);
  assert.equal(take("mod+q", "mac"), "refuse");
  assert.equal(take("cmd+tab", "mac"), "refuse");
  assert.equal(take("mod+q", "linux"), null);
  assert.equal(take("alt+f4", "windows"), "refuse");
  assert.equal(take("alt+space", "windows"), "warn");
  assert.equal(take("meta+s", "windows"), "warn");
  assert.equal(take("meta+s", "linux"), "warn");
  assert.equal(take("meta+s", "mac"), null);
  // 两步键的任何一步被拿走都算。
  assert.equal(take("mod+k mod+q", "mac"), "refuse");
  assert.ok(refusalsOf(seq("cmd+w"), "pane", "mac", []).length > 0);
  assert.deepEqual(refusalsOf(seq("cmd+w"), "pane", "linux", []), []);
});

test("a bad entry falls back to the default and is reported", () => {
  const raw = {
    help: "ctrl+",
    close_tab: ["mod+alt+w", "s"],
    save: 3,
    focus_pane_1: Array.from({ length: 9 }, (_, i) => `mod+alt+${i}`),
    split_right: "mod+alt+backslash",
  };
  const { keymap, problems } = resolveKeymap(raw, "linux", clipboardChords("linux"));
  // 坏的整条用默认键，好的照用。
  assert.deepEqual(labelsOf(keymap, "help"), ["?"]);
  assert.deepEqual(labelsOf(keymap, "close_tab"), ["Ctrl+Shift+W"]);
  assert.deepEqual(labelsOf(keymap, "save"), ["Ctrl+S"]);
  assert.deepEqual(labelsOf(keymap, "focus_pane_1"), ["Ctrl+1"]);
  assert.deepEqual(labelsOf(keymap, "split_right"), ["Ctrl+Alt+\\"]);
  // 按命令表顺序报：键、文件里的值、原因、用了什么。
  assert.deepEqual(problems, [
    {
      kind: "bad",
      id: "close_tab",
      raw: ["mod+alt+w", "s"],
      reasons: [{ written: "s", reason: { text: "This command also runs in terminals and text boxes: the key needs Ctrl, Alt, Cmd or a function key" } }],
      used: ["Ctrl+Shift+W"],
    },
    { kind: "bad", id: "focus_pane_1", raw: raw.focus_pane_1, reasons: [{ written: null, reason: { text: "At most {n} keys per command", values: { n: "8" } } }], used: ["Ctrl+1"] },
    { kind: "bad", id: "save", raw: 3, reasons: [{ written: null, reason: { text: "Write a key or a list of keys in quotes" } }], used: ["Ctrl+S"] },
    {
      kind: "bad",
      id: "help",
      raw: "ctrl+",
      reasons: [{ written: "ctrl+", reason: { text: '"{step}" has no key after +: write plus for the + key', values: { step: "ctrl+" } } }],
      used: ["?"],
    },
  ]);
  // 两步键给了冒泡阶段命令、数组里混着别的类型，也是坏值。
  const more = resolveKeymap({ save: "mod+k mod+s", help: ["f1", 1] }, "mac", clipboardChords("mac"));
  assert.deepEqual(
    more.problems.map((p) => (p.kind === "bad" ? [p.id, p.reasons.map(flat), p.used] : p)),
    [
      ["save", ["mod+k mod+s: Only commands that work in terminals take two-step keys"], ["Cmd+S", "Ctrl+S"]],
      ["help", ["Write a key or a list of keys in quotes"], ["?"]],
    ],
  );
  // `keys` 本身不是表：全部用默认，报一条。
  for (const bad of [3, "mod+t", ["mod+t"]]) {
    const whole = resolveKeymap(bad, "linux", []);
    assert.deepEqual(whole.problems, [{ kind: "bad", id: null, raw: bad, reasons: [{ written: null, reason: { text: "[keys] must be a table of command = key" } }], used: [] }]);
    assert.equal(whole.keymap.bindings.length, defaultKeymap("linux").bindings.length);
  }
  // 没写 `[keys]`、写了空表：没有问题，键表就是默认。
  assert.deepEqual(resolveKeymap(undefined, "linux", []).problems, []);
  assert.deepEqual(resolveKeymap({}, "linux", []).problems, []);
});

test("unknown and fixed ids are reported as ignored", () => {
  const { keymap, problems } = resolveKeymap({ new_tab: "mod+t", terminal_copy: "mod+c", close_overlay: [], help: "f1" }, "linux", []);
  assert.deepEqual(problems, [
    { kind: "ignored", id: "new_tab", fixed: false },
    { kind: "ignored", id: "terminal_copy", fixed: true },
    { kind: "ignored", id: "close_overlay", fixed: true },
  ]);
  // 与坏值一起时，坏值在前（同字段表的横幅顺序）。
  assert.deepEqual(
    resolveKeymap({ nope: "f1", help: "ctrl+" }, "linux", []).problems.map((p) => [p.kind, p.id]),
    [
      ["bad", "help"],
      ["ignored", "nope"],
    ],
  );
  // 忽略的不影响别的。
  assert.deepEqual(labelsOf(keymap, "help"), ["F1"]);
  assert.deepEqual(labelsOf(keymap, "new_shell_tab"), ["Ctrl+Shift+T"]);
});

test("keys of fixed rows are refused per platform", () => {
  const refused = (text: string, platform: Platform) => {
    const { problems } = resolveKeymap({ close_tab: text }, platform, clipboardChords(platform));
    return problems.length > 0 && problems[0]?.kind === "bad" ? problems[0].reasons.map(flat) : [];
  };
  const fixed = (text: string) => [`${text}: A fixed key uses this key`];
  // 终端的复制粘贴：按平台推出。
  assert.deepEqual(refused("ctrl+shift+c", "linux"), fixed("ctrl+shift+c"));
  assert.deepEqual(refused("mod+shift+v", "linux"), fixed("mod+shift+v"));
  assert.deepEqual(refused("ctrl+c", "linux"), []);
  assert.deepEqual(refused("ctrl+c", "windows"), fixed("ctrl+c"));
  assert.deepEqual(refused("mod+v", "windows"), fixed("mod+v"));
  assert.deepEqual(refused("mod+c", "mac"), fixed("mod+c"));
  assert.deepEqual(refused("ctrl+c", "mac"), []);
  // 别的固定行三个平台都一样。
  for (const platform of PLATFORMS) {
    for (const text of ["alt+left", "alt+down", "ctrl+enter", "meta+enter", "shift+f10"]) {
      assert.deepEqual(refused(text, platform), fixed(text), `${platform}: ${text}`);
    }
  }
  // 默认表与本平台的复制粘贴键也不撞。
  for (const platform of PLATFORMS) assert.deepEqual(resolveKeymap({}, platform, clipboardChords(platform)).problems, []);
});

test("terminal warnings name what the program loses", () => {
  const warn = (text: string, scope: Scope, platform: Platform = "linux") => warningsOf(seq(text), scope, platform);
  assert.deepEqual(warn("ctrl+c", "pane"), [{ kind: "terminal", loss: "control", key: "ctrl+c", what: "interrupt" }]);
  assert.deepEqual(warn("ctrl+d", "app"), [{ kind: "terminal", loss: "control", key: "ctrl+d", what: "end of input" }]);
  assert.deepEqual(warn("ctrl+[", "global"), [{ kind: "terminal", loss: "control", key: "ctrl+[", what: "Esc" }]);
  assert.deepEqual(warn("ctrl+g", "pane"), [{ kind: "terminal", loss: "control", key: "ctrl+g", what: null }]);
  assert.deepEqual(warn("alt+b", "pane"), [{ kind: "terminal", loss: "meta", key: "alt+b", what: null }]);
  assert.deepEqual(warn("alt+2", "pane", "mac"), [{ kind: "terminal", loss: "meta", key: "alt+2", what: null }]);
  assert.deepEqual(warn("ctrl+alt+q", "pane", "windows"), [{ kind: "terminal", loss: "altgr", key: "ctrl+alt+q", what: null }]);
  assert.deepEqual(warn("ctrl+alt+q", "pane", "linux"), []);
  assert.deepEqual(warn("f10", "pane"), [{ kind: "terminal", loss: "function", key: "f10", what: null }]);
  // 两步键每一步都看：默认的 `mod+k` 前缀吞掉 Ctrl+K。
  assert.deepEqual(warn("mod+k mod+backslash", "pane"), [{ kind: "terminal", loss: "control", key: "ctrl+k", what: "delete to the line end" }]);
  // 不警告：0x1c、带 Shift 的 Ctrl、F13 以上、macOS 的 Cmd、冒泡阶段命令（不拦终端）。
  for (const text of ["ctrl+backslash", "ctrl+4", "ctrl+shift+t", "f13", "shift+f5", "ctrl+1"]) assert.deepEqual(warn(text, "pane"), [], text);
  assert.deepEqual(warn("mod+k", "pane", "mac"), []);
  assert.deepEqual(warn("ctrl+c", "content"), []);
  // 系统可能拿走的键另有一条，范围不限。
  assert.deepEqual(warn("meta+s", "content", "windows"), [{ kind: "system" }]);
  // `resolveKeymap` 给出每个键的警告：默认表里只有两步键的 Ctrl+K 前缀。
  const linux = resolveKeymap({ close_tab: "ctrl+w" }, "linux", clipboardChords("linux"));
  assert.deepEqual(
    linux.warnings.filter((w) => w.id === "close_tab" || w.id === "split_down"),
    [
      { id: "close_tab", written: "ctrl+w", warning: { kind: "terminal", loss: "control", key: "ctrl+w", what: "delete a word" } },
      { id: "split_down", written: "mod+k mod+backslash", warning: { kind: "terminal", loss: "control", key: "ctrl+k", what: "delete to the line end" } },
    ],
  );
  assert.deepEqual(resolveKeymap({}, "mac", clipboardChords("mac")).warnings, []);
});

test("a shared key is described with who runs and when", () => {
  const keymap = buildKeymap("linux", { close_tab: ["mod+shift+t"] });
  const of = (id: string) => {
    const binding = keymap.bindings.find((b) => b.id === id);
    assert.ok(binding !== undefined, id);
    return describeShare(keymap, binding);
  };
  // 不同范围各管一段：有聚焦格时关标签页，没有时开新标签页（PLAN §4.39.7 草图的例子）。
  assert.deepEqual(of("close_tab"), {
    runs: "always",
    peers: [{ id: "new_shell_tab", shadowedIn: [], shadowsIn: ["pane_typing", "pane_elsewhere"] }],
  });
  assert.deepEqual(of("new_shell_tab"), {
    runs: "sometimes",
    peers: [{ id: "close_tab", shadowedIn: ["pane_typing", "pane_elsewhere"], shadowsIn: [] }],
  });
  // 不共用的键没有说明。
  assert.equal(of("open_flow"), null);
  // 同一范围：用户写的先，默认的那条总被遮住。
  const same = buildKeymap("linux", { new_shell_tab: ["mod+shift+g"] });
  const flow = same.bindings.find((b) => b.id === "open_flow");
  assert.ok(flow !== undefined);
  assert.deepEqual(describeShare(same, flow), {
    runs: "never",
    peers: [{ id: "new_shell_tab", shadowedIn: ["no_pane_typing", "no_pane_elsewhere", "pane_typing", "pane_elsewhere"].sort(bySituation), shadowsIn: [] }],
  });
  // 单步键排在两步键的前缀前面：两步键按不出来。
  const prefix = buildKeymap("linux", { close_tab: ["mod+k"] });
  const down = prefix.bindings.find((b) => b.id === "split_down");
  assert.ok(down !== undefined);
  const described = describeShare(prefix, down);
  assert.equal(described?.runs, "never");
  assert.deepEqual(described?.peers.map((p) => [p.id, p.shadowedIn]), [["close_tab", ["pane_typing", "pane_elsewhere"]]]);
});

const SITUATION_ORDER = ["overlay", "pane_typing", "pane_elsewhere", "no_pane_typing", "no_pane_elsewhere"];

function bySituation(a: string, b: string): number {
  return SITUATION_ORDER.indexOf(a) - SITUATION_ORDER.indexOf(b);
}

test("recorded keys are written with mod, and ctrl where Cmd would be a macOS system key", () => {
  const stroke = (text: string) => strokeFromText(text);
  // macOS：Cmd 写 mod、Ctrl 照写 ctrl。
  assert.equal(writtenFor([stroke("meta+shift+t")], "mac"), "mod+shift+t");
  assert.equal(writtenFor([stroke("ctrl+tab")], "mac"), "ctrl+tab");
  // 其余平台：Ctrl 写 mod；换成 Cmd 会落在 macOS 系统名单上的写 ctrl（Ctrl+Tab、Ctrl+Q、Ctrl+W）。
  assert.equal(writtenFor([stroke("ctrl+shift+t")], "windows"), "mod+shift+t");
  assert.equal(writtenFor([stroke("ctrl+tab")], "windows"), "ctrl+tab");
  assert.equal(writtenFor([stroke("ctrl+q")], "linux"), "ctrl+q");
  assert.equal(writtenFor([stroke("ctrl+w")], "linux"), "ctrl+w");
  // Win / Super、Alt、Shift 照录；反斜杠写 backslash；两步逐步写。
  assert.equal(writtenFor([stroke("alt+shift+meta+f5")], "linux"), "alt+shift+meta+f5");
  assert.equal(writtenFor([stroke("ctrl+k"), stroke("ctrl+backslash")], "windows"), "mod+k mod+backslash");
  assert.equal(writtenFor([stroke("?")], "linux"), "?");
  // 写出来的都能读回同一个键。
  for (const platform of PLATFORMS) {
    for (const text of ["ctrl+alt+w", "ctrl+tab", "meta+k left", "f6"]) {
      const written = writtenFor(canonical(seq(text), platform), platform);
      assert.equal(seqText(canonical(seq(written), platform)), seqText(canonical(seq(text), platform)), `${platform}: ${text}`);
    }
  }
});

test("a command whose keys equal its defaults is removed from [keys]", () => {
  // 与默认相同（不计顺序、按本平台规范形）：删掉那一行。
  assert.deepEqual(keysEdit("close_tab", ["mod+shift+w"], "linux"), { kind: "remove" });
  assert.deepEqual(keysEdit("close_tab", ["ctrl+shift+w"], "linux"), { kind: "remove" });
  assert.deepEqual(keysEdit("save", ["ctrl+s", "mod+s"], "mac"), { kind: "remove" });
  assert.deepEqual(keysEdit("save", ["mod+s"], "windows"), { kind: "remove" });
  // 不同：一个键写字符串，几个写数组，全删是解绑 `[]`；规范形重复的只留第一个。
  assert.deepEqual(keysEdit("close_tab", ["mod+alt+w"], "linux"), { kind: "set", value: "mod+alt+w" });
  assert.deepEqual(keysEdit("close_tab", ["mod+shift+w", "mod+alt+w"], "linux"), { kind: "set", value: ["mod+shift+w", "mod+alt+w"] });
  assert.deepEqual(keysEdit("focus_pane_8", [], "linux"), { kind: "set", value: [] });
  assert.deepEqual(keysEdit("new_shell_tab", ["mod+t", "ctrl+t"], "linux"), { kind: "set", value: "mod+t" });
  assert.deepEqual(keysEdit("save", ["mod+s"], "mac"), { kind: "set", value: "mod+s" });
});

test("a recorded key is checked against the keymap with only that command changed", () => {
  const keymap = defaultKeymap("linux");
  const next = withKeys(keymap, "new_shell_tab", ["mod+shift+t", "mod+shift+g"]);
  assert.deepEqual(labelsOf(next, "new_shell_tab"), ["Ctrl+Shift+T", "Ctrl+Shift+G"]);
  assert.deepEqual(labelsOf(next, "open_flow"), ["Ctrl+Shift+G"]);
  assert.equal(next.bindings.length, keymap.bindings.length + 1);
  // 换上的都算用户写的：同为应用范围，用户写的先跑（PLAN §4.39.9 实测第 3 步）。
  const added = next.bindings.find((b) => b.id === "new_shell_tab" && seqText(b.steps) === "ctrl+shift+g");
  assert.ok(added !== undefined && added.user);
  assert.deepEqual(describeShare(next, added), { runs: "always", peers: [{ id: "open_flow", shadowedIn: [], shadowsIn: ["pane_typing", "pane_elsewhere", "no_pane_typing", "no_pane_elsewhere"] }] });
  // 原来的键表不变。
  assert.deepEqual(labelsOf(keymap, "new_shell_tab"), ["Ctrl+Shift+T"]);
});
