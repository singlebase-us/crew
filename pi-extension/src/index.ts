// crew 自带的 pi 扩展：Commander 模式（PLAN §4.20）。判断与拼装都在 commander.ts，这里只接 pi 的事件。
// 不拦工具；系统提示只加一个 section：crew 从 teamup 手册切出的铁律段（CREW_TEAMUP_BRIEF 指向的文件）。
// 只读 crew 自己的数据（crew staff / crew brief / 铁律段文件）。crew 取 CREW_BIN，没有时从 PATH 找。
// `crew run` 给 role = commander 的 pi 员工自动加载它：源码嵌在 crew 二进制里，上岗时写到 <CREW_HOME>/cache/pi-commander/。

import { readFileSync } from "node:fs";
import { compact, type ExtensionAPI, type ExtensionContext } from "@earendil-works/pi-coding-agent";
import {
  applyTeamupSection,
  BRIEF_TYPE,
  type Brief,
  briefBlock,
  canEnable,
  claimOnce,
  crewCommand,
  composeSummary,
  type Identity,
  parseCommand,
  parseRole,
  release,
  STATE_TYPE,
  savedState,
  statusText,
  loadTeamupBrief,
  stripBrief,
  teamupBriefPath,
  wantedOnStart,
} from "./commander.ts";

const STATUS_KEY = "crew-commander";
const TIMEOUT_MS = 10_000;

export default function commander(pi: ExtensionAPI) {
  // 另一份副本（pi install 的 + crew run 的 -e）已注册过：这份什么都不注册，免得 flag 冲突让 pi 起不来。
  const store = globalThis as unknown as Record<symbol, unknown>;
  if (!claimOnce(store)) return;
  pi.on("session_shutdown", async () => release(store));

  const crew = crewCommand(process.env);
  let enabled = false;
  let identity: Identity = { kind: "plain" };

  pi.registerFlag("commander", {
    description: "Start in crew Commander mode (on-duty staff in context and in compaction summaries)",
    type: "boolean",
    default: false,
  });

  async function readIdentity(ctx: ExtensionContext): Promise<Identity> {
    const name = process.env["CREW_STAFF"]?.trim();
    if (!name) return { kind: "plain" };
    const out = await pi.exec(crew, ["staff", name, "--json"], { timeout: TIMEOUT_MS, cwd: ctx.cwd });
    return { kind: "staff", name, role: out.code === 0 ? parseRole(out.stdout) : undefined };
  }

  async function readBrief(ctx: ExtensionContext, signal?: AbortSignal): Promise<{ brief?: Brief; error?: string }> {
    try {
      const out = await pi.exec(crew, ["brief", "--json"], {
        timeout: TIMEOUT_MS,
        cwd: ctx.cwd,
        ...(signal ? { signal } : {}),
      });
      if (out.code !== 0) return { error: out.stderr.trim().split("\n")[0] || `crew brief exited with ${out.code}` };
      return { brief: JSON.parse(out.stdout) as Brief };
    } catch (e) {
      return { error: e instanceof Error ? e.message : String(e) };
    }
  }

  /** 跑一次 crew brief：刷新状态栏；inject 时把结果作为一条消息放进上下文（存进 session，不触发回合）。 */
  async function refresh(ctx: ExtensionContext, inject: boolean) {
    const { brief, error } = await readBrief(ctx);
    if (!enabled) return;
    ctx.ui.setStatus(STATUS_KEY, statusText(brief));
    if (inject) pi.sendMessage({ customType: BRIEF_TYPE, content: briefBlock(brief, error), display: true });
  }

  function turnOff(ctx: ExtensionContext) {
    enabled = false;
    ctx.ui.setStatus(STATUS_KEY, undefined);
  }

  pi.on("session_start", async (_event, ctx) => {
    identity = await readIdentity(ctx);
    const saved = savedState(ctx.sessionManager.getBranch());
    const flag = pi.getFlag("commander") === true;
    if (!wantedOnStart(flag, saved, identity)) return turnOff(ctx);
    const decision = canEnable(identity);
    if (!decision.ok) {
      turnOff(ctx);
      ctx.ui.notify(decision.reason, "warning");
      return;
    }
    enabled = true;
    if (saved !== true) pi.appendEntry(STATE_TYPE, { enabled: true });
    await refresh(ctx, true);
  });

  // 铁律段是上岗时写好的静态文本：第一次用到时读一次并缓存，读不到只提示一次。
  const teamupPath = teamupBriefPath(process.env);
  let teamup: { brief?: string } | undefined;
  function teamupBrief(ctx: ExtensionContext): string | undefined {
    if (!teamupPath) return undefined;
    if (!teamup) {
      const loaded = loadTeamupBrief(teamupPath, (path) => readFileSync(path, "utf8"));
      if (loaded.error) ctx.ui.notify(`Commander rules not injected (${loaded.error})`, "warning");
      teamup = loaded;
    }
    return teamup.brief;
  }

  // 放进 section 而不是改写整份系统提示：pi 只在内容变化时补一次，不破坏缓存前缀。
  pi.on("before_agent_start", (event, ctx) => {
    applyTeamupSection(event.systemPromptOptions, enabled ? teamupBrief(ctx) : undefined, enabled);
  });

  pi.on("agent_settled", async (_event, ctx) => {
    if (enabled) await refresh(ctx, false);
  });

  pi.registerCommand("commander", {
    description: "Commander mode: /commander [on|off|status]",
    handler: async (args, ctx) => {
      const action = parseCommand(args);
      if (!action) {
        ctx.ui.notify("usage: /commander [on|off|status]", "error");
        return;
      }
      if (action === "status") {
        ctx.ui.notify(`Commander mode is ${enabled ? "on" : "off"}`, "info");
        return;
      }
      if (action === "off") {
        if (enabled) pi.appendEntry(STATE_TYPE, { enabled: false });
        turnOff(ctx);
        ctx.ui.notify("Commander mode is off", "info");
        return;
      }
      const decision = canEnable(identity);
      if (!decision.ok) {
        ctx.ui.notify(decision.reason, "error");
        return;
      }
      if (!enabled) pi.appendEntry(STATE_TYPE, { enabled: true });
      enabled = true;
      await refresh(ctx, true);
      ctx.ui.notify("Commander mode is on", "info");
    },
  });

  // 摘要开头固定放当前的在岗员工块，其余用 pi 默认的摘要算法；默认算法拿不到认证时退回 pi 自己的压缩。
  pi.on("session_before_compact", async (event, ctx) => {
    if (!enabled) return undefined;
    const { preparation, customInstructions, signal } = event;
    const { brief, error } = await readBrief(ctx, signal);
    const auth = await ctx.modelRegistry.getApiKeyAndHeaders(ctx.model);
    if (!auth.ok) {
      ctx.ui.notify(`Commander summary skipped (${auth.error}); using the default compaction`, "warning");
      return undefined;
    }
    const prepared = preparation.previousSummary
      ? { ...preparation, previousSummary: stripBrief(preparation.previousSummary) }
      : preparation;
    try {
      const result = await compact(
        prepared,
        ctx.model,
        auth.apiKey,
        auth.headers,
        customInstructions,
        signal,
        ctx.thinkingLevel,
        undefined,
        auth.env,
      );
      return { compaction: { ...result, summary: composeSummary(briefBlock(brief, error), result.summary) } };
    } catch (e) {
      if (signal.aborted) throw e;
      const message = e instanceof Error ? e.message : String(e);
      ctx.ui.notify(`Commander summary failed (${message}); using the default compaction`, "warning");
      return undefined;
    }
  });
}
