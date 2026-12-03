// 右键：哪些地方保留浏览器自己的菜单。假的 `closest` 只回答「这个目标的祖上有没有这个选择器」。

import assert from "node:assert/strict";
import { test } from "node:test";
import { wantsNativeMenu } from "./nativeMenu.ts";

/** 一个目标：`selectors` 是它的祖先链（含自己）能匹配上的选择器。 */
function target(selectors: string[]) {
  return {
    closest(selector: string): unknown {
      const asked = selector.split(",").map((part) => part.trim());
      return selectors.some((own) => asked.includes(own)) ? {} : null;
    },
  };
}

test("输入框、可编辑区、编辑器保留系统菜单", () => {
  assert.equal(wantsNativeMenu(target(["input"])), true);
  assert.equal(wantsNativeMenu(target(["textarea"])), true);
  assert.equal(wantsNativeMenu(target(["select"])), true);
  assert.equal(wantsNativeMenu(target(["[contenteditable]"])), true);
  assert.equal(wantsNativeMenu(target([".cm-content"])), true);
  assert.equal(wantsNativeMenu(target([".cm-editor"])), true);
  assert.equal(wantsNativeMenu(target(["[data-native-menu]"])), true);
});

test("列表行、正文、空白处、终端换成应用自己的菜单", () => {
  assert.equal(wantsNativeMenu(target([])), false);
  assert.equal(wantsNativeMenu(null), false);
  // 只匹配到无关的祖先（例如整页容器）也不算。
  assert.equal(wantsNativeMenu(target(["main", "body"])), false);
  // 终端有自己的菜单（`term/menu.ts`），不再保留浏览器的。
  assert.equal(wantsNativeMenu(target([".xterm"])), false);
});
