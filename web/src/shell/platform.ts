// 平台判断只给文案用（「按 Ctrl+Shift+T」还是「Cmd+Shift+T」）。真正的组合键分发在 `keys/`，
// 它不许 import 任何东西（PLAN §4.26 模块边界），所以那边自己留了一份 `isMac`。
//
// 用 `navigator.platform` 而不是 `navigator.userAgentData`：后者 Safari / Firefox 没有。

export function isMac(): boolean {
  return /Mac|iPhone|iPad/.test(navigator.platform);
}
