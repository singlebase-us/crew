import assert from "node:assert/strict";
import { test } from "node:test";
import { agentIconName, agentIconOf } from "./agentIcon.ts";

test("agentIconName maps pi, claude and codex to their brand icons", () => {
  assert.equal(agentIconName("pi"), "pi");
  assert.equal(agentIconName("claude"), "claude");
  // hc 的 OSC 7501 报的是 claude-code（herdr 的 `herdr.d.ts`）。
  assert.equal(agentIconName("claude-code"), "claude");
  assert.equal(agentIconName("codex"), "codex");
  assert.equal(agentIconName("  Claude-Code  "), "claude");
});

test("agentIconName returns null for unknown or missing agents", () => {
  for (const agent of [null, undefined, "", "zsh", "powershell.exe", "claude-desktop", "codex-unknown"]) {
    assert.equal(agentIconName(agent), null);
  }
});

test("agentIconOf 先看 hc 认出的 agent，认不出来时用员工档案里的", () => {
  // hc 认出来了：以 hc 为准（员工档案可能刚被改过，但正在跑的进程才是事实）。
  assert.equal(agentIconOf("claude-code", "pi"), "claude");
  // 刚启动：hc 报的是前台程序，按档案画。
  assert.equal(agentIconOf("zsh", "codex"), "codex");
  assert.equal(agentIconOf(null, "pi"), "pi");
  // 两边都认不出（档案没加载完 / 员工用的 agent 不在这三种里）：没有图标。
  assert.equal(agentIconOf("zsh", "powershell.exe"), null);
  assert.equal(agentIconOf(null, null), null);
  assert.equal(agentIconOf(undefined, undefined), null);
});
