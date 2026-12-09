// 有效键表：默认表按平台自洽、改键与解绑、共用键的四条顺序、范围对键的限制（PLAN §4.39.5）。

import assert from "node:assert/strict";
import { test } from "node:test";
import { canonical, parseKeys, seqText, strokeFromText, type KeySeq, type Platform } from "./chord.ts";
import { COMMANDS, defaultsFor, systemTakes, type Scope } from "./commands.ts";
import { buildKeymap, defaultKeymap, labelsOf, pick, pickSecond, refusalsOf, type Binding, type Keymap, type Picked } from "./resolve.ts";

const PLATFORMS: readonly Platform[] = ["mac", "windows", "linux"];

function seq(text: string): KeySeq {
  const parsed = parseKeys(text);
  if (!parsed.ok) throw new Error(`${text}: ${parsed.reason}`);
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
        assert.deepEqual(refusalsOf(parsed.seq, command.scope, platform), [], `${platform}: ${command.id} = ${text}`);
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
    assert.ok(refusalsOf(seq("s"), scope, "linux").length > 0, scope);
    assert.ok(refusalsOf(seq("shift+left"), scope, "linux").length > 0, scope);
    assert.deepEqual(refusalsOf(seq("f6"), scope, "linux"), [], scope);
    assert.deepEqual(refusalsOf(seq("alt+s"), scope, "linux"), [], scope);
  }
  // 不带修饰键的 Esc / Tab / Enter 什么范围都不行。
  for (const key of ["escape", "tab", "enter", "shift+tab"]) assert.ok(refusalsOf(seq(key), "page", "linux").length > 0, key);
});

test("page commands refuse unmodified named keys", () => {
  for (const key of ["left", "space", "pageup", "home", "backspace", "delete", "insert", "contextmenu"]) {
    assert.ok(refusalsOf(seq(key), "page", "linux").length > 0, key);
  }
  for (const key of ["?", "/", "f1", "ctrl+left"]) assert.deepEqual(refusalsOf(seq(key), "page", "linux"), [], key);
});

test("only capture-phase commands take chords", () => {
  assert.deepEqual(refusalsOf(seq("mod+k mod+s"), "pane", "linux"), []);
  assert.ok(refusalsOf(seq("mod+k mod+s"), "content", "linux").length > 0);
  assert.ok(refusalsOf(seq("mod+k ?"), "page", "linux").length > 0);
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
  assert.ok(refusalsOf(seq("cmd+w"), "pane", "mac").length > 0);
  assert.deepEqual(refusalsOf(seq("cmd+w"), "pane", "linux"), []);
});
