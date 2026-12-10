// `watchTheme`（ADR 0009 §3.11）：不需要 React，系统明暗与 app.toml 变了都重新写页面。跑法：make web-test。

import assert from "node:assert/strict";
import { test } from "node:test";
import type { ConfigStore } from "../prefs/store.ts";
import { SWITCHING_ATTR, type ThemeRoot } from "../theme/apply.ts";
import { type ThemeChoice, currentTheme, watchTheme } from "./theme.ts";

function fakeRoot() {
  const props = new Map<string, string>();
  const attrs = new Map<string, string>();
  let writes = 0;
  const root: ThemeRoot = {
    style: {
      setProperty(name, value) {
        writes += 1;
        props.set(name, value);
      },
    },
    setAttribute: (name, value) => void attrs.set(name, value),
    removeAttribute: (name) => void attrs.delete(name),
  };
  return { root, props, attrs, writes: () => writes };
}

function fakeConfig(initial: ThemeChoice) {
  let choice = initial;
  const listeners = new Set<() => void>();
  const config = {
    state: () => ({ values: { "ui.theme": choice } }),
    subscribe(listener: () => void) {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
  } as unknown as Pick<ConfigStore, "state" | "subscribe">;
  return {
    config,
    set(next: ThemeChoice) {
      choice = next;
      for (const listener of listeners) listener();
    },
    listeners,
  };
}

/** 替身 `matchMedia("(prefers-color-scheme: light)")`。 */
function fakeMedia(light: boolean) {
  const listeners = new Set<() => void>();
  const media = {
    matches: light,
    addEventListener: (_type: string, listener: () => void) => void listeners.add(listener),
    removeEventListener: (_type: string, listener: () => void) => void listeners.delete(listener),
  } as unknown as Pick<MediaQueryList, "matches" | "addEventListener" | "removeEventListener">;
  return {
    media,
    flip(next: boolean) {
      (media as { matches: boolean }).matches = next;
      for (const listener of listeners) listener();
    },
    listeners,
  };
}

const noFrame = () => {};

test("watchTheme applies once at start, follows a system change while set to system, and tells the shell", () => {
  const page = fakeRoot();
  const cfg = fakeConfig("system");
  const sys = fakeMedia(false);
  const told: string[] = [];
  const stop = watchTheme({ setUiTheme: (a) => told.push(a), config: cfg.config, media: sys.media, root: page.root, frame: noFrame });
  assert.equal(page.props.get("--bg"), "#0B0C0E");
  assert.equal(page.attrs.get("data-theme"), "dark");
  assert.equal(page.attrs.has(SWITCHING_ATTR), false, "the first apply does not suppress transitions");
  assert.deepEqual(told, ["dark"]);

  sys.flip(true);
  assert.equal(page.props.get("--bg"), "#F6F7F9");
  assert.equal(page.attrs.get("data-theme"), "light");
  assert.equal(page.attrs.has(SWITCHING_ATTR), true);
  assert.deepEqual(told, ["dark", "light"]);
  assert.equal(currentTheme().name, "crew Light");
  stop();
  assert.equal(sys.listeners.size, 0);
  assert.equal(cfg.listeners.size, 0);
});

test("a fixed choice ignores the system; changing ui.theme repaints", () => {
  const page = fakeRoot();
  const cfg = fakeConfig("dark");
  const sys = fakeMedia(true);
  const told: string[] = [];
  const stop = watchTheme({ setUiTheme: (a) => told.push(a), config: cfg.config, media: sys.media, root: page.root, frame: noFrame });
  assert.equal(page.attrs.get("data-theme"), "dark");
  const writes = page.writes();
  sys.flip(false);
  sys.flip(true);
  assert.equal(page.writes(), writes, "nothing is written while the result stays the same");
  assert.deepEqual(told, ["dark"]);

  cfg.set("light");
  assert.equal(page.attrs.get("data-theme"), "light");
  assert.deepEqual(told, ["dark", "light"]);
  cfg.set("system"); // 系统现在是浅色：结果不变，不写、不告诉外壳
  assert.deepEqual(told, ["dark", "light"]);
  stop();
});
