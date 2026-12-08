// 在岗实例前的 coding agent 图标（用户 2026-12-08）：只认 crew 支持的三种 agent，别名归一成同一个键。
//
// `hc ls --json` 报的是 agent 自己发的 OSC 7501 `app` 名，claude 报的是 `claude-code` 而不是
// `claude`（`herdr-app/defaults/herdr.d.ts`），所以这里不能只做字符串相等；其余名字（zsh、
// powershell.exe……）不是 crew 能派的 agent，返回 null，由调用方决定要不要占位。
//
// 判断是纯函数：`svg` 在 `agentIcon.tsx`，`node --test` 不走 JSX，只测这个文件。

export type AgentIconKey = "pi" | "claude" | "codex";

const KEYS: Readonly<Record<string, AgentIconKey>> = {
  pi: "pi",
  claude: "claude",
  "claude-code": "claude",
  codex: "codex",
};

/** agent 名 → 图标键；不认识的 agent、空值都返回 null。 */
export function agentIconName(agent: string | null | undefined): AgentIconKey | null {
  if (typeof agent !== "string") return null;
  const name = agent.trim().toLowerCase();
  return KEYS[name] ?? null;
}

/** 图标和悬停提示上的 agent 名（品牌名，不进词典）。 */
export const AGENT_ICON_LABELS: Readonly<Record<AgentIconKey, string>> = {
  pi: "pi",
  claude: "Claude",
  codex: "Codex",
};
