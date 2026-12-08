// WebGL 开关的取舍、「图集合并后全部重传」的合并与撤销（`glAtlas.ts`），以及升级后提醒删兜底的守卫。

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { test } from "node:test";
import { AtlasWatch, type Reatlasable, wantsGl } from "./glAtlas.ts";

test("auto uses WebGL until it fails once; on always tries; off never does", () => {
  assert.equal(wantsGl("auto", false), true);
  assert.equal(wantsGl("auto", true), false);
  assert.equal(wantsGl("on", true), true);
  assert.equal(wantsGl("off", false), false);
});

/** 记下每次被设的 `windowOptions`；`theme` 只用来看它有没有被换掉。 */
function fake(windowOptions: object | undefined, theme: object = {}): Reatlasable & { sets: object[]; options: { theme: object } } {
  const sets: object[] = [];
  let current = windowOptions;
  return {
    sets,
    options: {
      theme,
      get windowOptions() {
        return current;
      },
      set windowOptions(value: object | undefined) {
        if (value !== undefined) sets.push(value);
        current = value;
      },
    },
  };
}

test("an atlas merge re-sets every WebGL terminal's windowOptions once, after the current frame, with the same content", () => {
  const queued: (() => void)[] = [];
  const watch = new AtlasWatch((callback) => queued.push(callback));
  const original = { setWinLines: true };
  const a = fake(original);
  const b = fake(undefined);
  watch.add(a);
  watch.add(b);
  // 一次合并：每个共用图集的终端都转发几次删页事件。
  watch.atlasMerged();
  watch.atlasMerged();
  watch.atlasMerged();
  assert.equal(queued.length, 1);
  assert.deepEqual(a.sets, []);
  queued.shift()?.();
  assert.equal(a.sets.length, 1);
  assert.notEqual(a.sets[0], original);
  assert.deepEqual(a.sets[0], original);
  assert.deepEqual(b.sets, [{}]);
  // 下一次合并重新排队。
  watch.atlasMerged();
  assert.equal(queued.length, 1);
});

test("an atlas merge leaves the theme object alone", () => {
  // 换了主题对象，xterm 会整套重算颜色、冲掉程序用 OSC 4/10/11 设的配色，`Engine.apply` 之后也会每次都再设一遍。
  const queued: (() => void)[] = [];
  const watch = new AtlasWatch((callback) => queued.push(callback));
  const palette = { background: "#101010" };
  const a = fake({}, palette);
  watch.add(a);
  watch.atlasMerged();
  queued.shift()?.();
  assert.equal(a.options.theme, palette);
});

test("a terminal that dropped WebGL is no longer touched on a merge", () => {
  const queued: (() => void)[] = [];
  const watch = new AtlasWatch((callback) => queued.push(callback));
  const a = fake({});
  const forget = watch.add(a);
  forget();
  watch.atlasMerged();
  queued.shift()?.();
  assert.deepEqual(a.sets, []);
});

test("the default scheduler runs the re-upload in a microtask", async () => {
  const watch = new AtlasWatch();
  const a = fake({});
  watch.add(a);
  watch.atlasMerged();
  assert.deepEqual(a.sets, []);
  await Promise.resolve();
  assert.equal(a.sets.length, 1);
});

test("the installed addon-webgl still lacks the upstream atlas fix, so AtlasWatch is still needed", () => {
  // 上游 xtermjs/xterm.js#5883（dc726a2a）给图集页加了全局单调的 `AtlasPage.nextVersion`。装进来的 addon 里一出现它，
  // 就说明升到了带修复的版本：按 PLAN §4.26「WebGL 字形图集合并后重传贴图」删掉 AtlasWatch，并用 `make web-mock`
  // 的 `mockCjk` 步骤复核没有错字，再删这条测试。
  const require = createRequire(import.meta.url);
  const lib = readFileSync(require.resolve("@xterm/addon-webgl"), "utf8");
  assert.equal(
    lib.includes("nextVersion"),
    false,
    "@xterm/addon-webgl now carries the upstream atlas fix (nextVersion): remove AtlasWatch as PLAN §4.26 says",
  );
});
