// 把主题写进页面（ADR 0009 §3.11）。跑法：make web-test。

import assert from "node:assert/strict";
import { test } from "node:test";
import { SWITCHING_ATTR, applyTheme, type ThemeRoot } from "./apply.ts";
import { CREW } from "./resolve.ts";

interface FakeRoot extends ThemeRoot {
  props: Map<string, string>;
  attrs: Map<string, string>;
  writes: number;
}

function fakeRoot(): FakeRoot {
  const props = new Map<string, string>();
  const attrs = new Map<string, string>();
  const root: FakeRoot = {
    props,
    attrs,
    writes: 0,
    style: {
      setProperty(name, value) {
        root.writes += 1;
        props.set(name, value);
      },
    },
    setAttribute: (name, value) => void attrs.set(name, value),
    removeAttribute: (name) => void attrs.delete(name),
  };
  return root;
}

/** 替身 rAF：攒着，`next()` 跑一帧。 */
function frames() {
  let queue: (() => void)[] = [];
  return {
    frame: (callback: () => void) => queue.push(callback),
    next() {
      const run = queue;
      queue = [];
      for (const callback of run) callback();
    },
    get pending() {
      return queue.length;
    },
  };
}

test("the first apply writes the 13 variables and data-theme without the switching attribute", () => {
  const root = fakeRoot();
  const raf = frames();
  assert.equal(applyTheme(root, CREW.light, null, raf.frame), true);
  assert.equal(root.props.size, 13);
  assert.equal(root.props.get("--bg"), "#F6F7F9");
  assert.equal(root.props.get("--shadow"), "#000000");
  assert.equal(root.attrs.get("data-theme"), "light");
  assert.equal(root.attrs.has(SWITCHING_ATTR), false);
  assert.equal(raf.pending, 0);
});

test("a changed theme sets data-theme-switching and takes it off two frames later", () => {
  const root = fakeRoot();
  const raf = frames();
  applyTheme(root, CREW.dark, null, raf.frame);
  assert.equal(applyTheme(root, CREW.light, CREW.dark, raf.frame), true);
  assert.equal(root.attrs.has(SWITCHING_ATTR), true);
  assert.equal(root.props.get("--bg"), "#F6F7F9");
  assert.equal(root.attrs.get("data-theme"), "light");
  raf.next();
  assert.equal(root.attrs.has(SWITCHING_ATTR), true, "still on after one frame");
  raf.next();
  assert.equal(root.attrs.has(SWITCHING_ATTR), false);
});

test("an unchanged theme writes nothing and sets no attribute", () => {
  const root = fakeRoot();
  const raf = frames();
  applyTheme(root, CREW.dark, null, raf.frame);
  const writes = root.writes;
  assert.equal(applyTheme(root, CREW.dark, { ...CREW.dark, css: { ...CREW.dark.css } }, raf.frame), false);
  assert.equal(root.writes, writes);
  assert.equal(root.attrs.has(SWITCHING_ATTR), false);
  assert.equal(raf.pending, 0);
});

test("a second switch before the first one's two frames keeps the attribute until its own two frames", () => {
  const root = fakeRoot();
  const raf = frames();
  applyTheme(root, CREW.dark, null, raf.frame);
  applyTheme(root, CREW.light, CREW.dark, raf.frame);
  raf.next();
  applyTheme(root, CREW.dark, CREW.light, raf.frame);
  raf.next(); // 第一次切换的第二帧：不摘
  assert.equal(root.attrs.has(SWITCHING_ATTR), true);
  raf.next();
  assert.equal(root.attrs.has(SWITCHING_ATTR), false);
  assert.equal(root.attrs.get("data-theme"), "dark");
});
