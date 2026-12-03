// 选择页与外壳约定的纯函数单测。跑法：make web-test。

import assert from "node:assert/strict";
import { test } from "node:test";
import { startingShown, themeOf, type StateView } from "./tauri.ts";

function state(starting: StateView["starting"]): StateView {
  return {
    config: { last: null, native: { exe: "", pinned: false, found: "", workdir: "" }, wsl: {}, ui_lang: null, ui_theme: null },
    distros: [],
    windows: true,
    home: "C:\\Users\\u",
    bundled: null,
    config_path: "",
    error: null,
    starting,
    ui_lang: null,
    ui_theme: null,
  };
}

test("startingShown: 外壳按保存的选择启动时只显示进度", () => {
  const wsl = { kind: "wsl", distro: "Ubuntu" } as const;
  assert.deepEqual(startingShown(state(wsl), ""), wsl);
  assert.deepEqual(startingShown(state({ kind: "native" }), "?x=1"), { kind: "native" });
});

test("startingShown: 没在启动、或托盘带 ?choose 打开时给表单", () => {
  assert.equal(startingShown(state(null), ""), null);
  assert.equal(startingShown(state({ kind: "native" }), "?choose=1"), null);
});

test("themeOf keeps dark and light and treats anything else as following the system", () => {
  assert.equal(themeOf("dark"), "dark");
  assert.equal(themeOf("light"), "light");
  assert.equal(themeOf(null), null);
  assert.equal(themeOf("system"), null);
});
