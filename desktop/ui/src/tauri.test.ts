// 选择页与外壳约定的纯函数单测。跑法：make web-test。

import assert from "node:assert/strict";
import { test } from "node:test";
import { startingShown, type StateView } from "./tauri.ts";

function state(starting: StateView["starting"]): StateView {
  return {
    config: { last: null, native: { exe: "", pinned: false, found: "", workdir: "" }, wsl: {}, ui_lang: null },
    distros: [],
    windows: true,
    home: "C:\\Users\\u",
    bundled: null,
    config_path: "",
    error: null,
    starting,
    ui_lang: null,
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
