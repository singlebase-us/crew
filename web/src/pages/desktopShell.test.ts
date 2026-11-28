// 设置页「运行位置」读外壳注入数据的校验（PLAN §4.12）。
// 跑法：make web-test。

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { currentDesktopShell, desktopShell } from "./desktopShell.ts";

const SWITCH = "/.crew-desktop/switch-location";

test("desktopShell: 外壳注入的两种运行位置原样读出", () => {
  assert.deepEqual(desktopShell({ location: { kind: "native" }, switch: SWITCH }), {
    location: { kind: "native" },
    switch: SWITCH,
  });
  assert.deepEqual(desktopShell({ location: { kind: "wsl", distro: "Ubuntu" }, switch: SWITCH }), {
    location: { kind: "wsl", distro: "Ubuntu" },
    switch: SWITCH,
  });
});

test("desktopShell: 没有或形状不对时当作不在桌面 app 里", () => {
  for (const bad of [
    undefined,
    null,
    "x",
    {},
    { location: { kind: "native" } },
    { location: { kind: "native" }, switch: "https://example.com/" },
    { location: { kind: "native" }, switch: "/api/staff" },
    { location: { kind: "wsl" }, switch: SWITCH },
    { location: { kind: "wsl", distro: "" }, switch: SWITCH },
    { location: { kind: "mac" }, switch: SWITCH },
  ]) {
    assert.equal(desktopShell(bad), null, JSON.stringify(bad));
  }
});

test("currentDesktopShell: 普通浏览器（node 里同样没有注入）返回 null", () => {
  assert.equal(currentDesktopShell(), null);
});

// 与 desktop/src/page.rs 的 SWITCH_PATH 同值。
test("保留路径与外壳一致", () => {
  const rust = readFileSync(new URL("../../../desktop/src/page.rs", import.meta.url), "utf8");
  assert.match(rust, new RegExp(`pub const SWITCH_PATH: &str = "${SWITCH.replaceAll(".", "\\.")}";`, "u"));
});
