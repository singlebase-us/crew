// `get_app_config` 的回复形状（PLAN §4.36.9）：页面只信核对过的视图，别的形状一律当没收到。

import assert from "node:assert/strict";
import { test } from "node:test";
import { EMPTY_VIEW, parseAppConfig } from "./appConfig.ts";

test("parseAppConfig reads the view and refuses other shapes", () => {
  const good = {
    path: "/home/u/.config/dev.herdrcrew.desktop/app.toml",
    revision: 7,
    exists: true,
    doc: { ui: { theme: "dark" }, terminal: { font_size: 14 } },
    error: null,
  };
  assert.deepEqual(parseAppConfig(good), good);
  // 文件读不出：doc 与行列都可以是 null。
  assert.deepEqual(
    parseAppConfig({
      path: "/tmp/app.toml",
      revision: 0,
      exists: false,
      doc: null,
      error: { line: null, column: null, message: "cannot read the file" },
    }),
    {
      path: "/tmp/app.toml",
      revision: 0,
      exists: false,
      doc: null,
      error: { line: null, column: null, message: "cannot read the file" },
    },
  );
  for (const bad of [
    null,
    "view",
    [],
    { ...good, revision: 1.5 },
    { ...good, revision: -1 },
    { ...good, path: 7 },
    { ...good, exists: "yes" },
    { ...good, doc: [1, 2] },
    { ...good, error: { message: 7 } },
    { ...good, error: { line: "3", message: "x" } },
    { path: "p", revision: 1, exists: true },
  ]) {
    assert.equal(parseAppConfig(bad), null, JSON.stringify(bad));
  }
  assert.equal(parseAppConfig({ path: "", revision: 0, exists: false, doc: {} , error: null })?.doc !== undefined, true);
  assert.deepEqual(EMPTY_VIEW.doc, {});
});
