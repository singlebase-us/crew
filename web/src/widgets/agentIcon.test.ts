import assert from "node:assert/strict";
import { test } from "node:test";
import { agentIconName } from "./agentIcon.ts";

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
