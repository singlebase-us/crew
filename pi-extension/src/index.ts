// crew 自带的 pi 扩展：Commander 模式（PLAN §4.20）。判断与拼装都在 commander.ts，这里只接 pi 的事件。
// 不拦工具；系统提示加两段：预渲染的 Commander 提示（crew_commander，直接 pi --commander 时）
// 和 crew 从 teamup 手册切出的铁律段（crew_teamup）。
// 只读 crew 自己的数据与 crew 写好的文件（crew staff / crew brief / 预渲染目录）。crew 取 CREW_BIN，没有时从 PATH 找。
// 直接 pi --commander 时还按 index.json 注册该 commander 的额外 MCP 服务器（与 crew run 的扩展相同），
// 关掉 Commander 时注销；经 crew run 上岗的会话不注册，那边的扩展已注册过。
// 在岗状态只进状态栏：开局和压缩摘要都不放员工块，Commander 需要时自己跑 crew brief。
// `crew run` 给 role = commander 的 pi 员工自动加载它：源码嵌在 crew 二进制里，上岗时写到 <CREW_HOME>/cache/pi-commander/。

import { readFileSync, realpathSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";
import type { ExtensionAPI, ExtensionContext } from "@earendil-works/pi-coding-agent";
import {
  applyCommanderSections,
  type Brief,
  canEnable,
  claimOnce,
  commanderContext,
  type ContextParts,
  crewCommand,
  crewHome,
  type Identity,
  parseCommand,
  type McpServerEntry,
  parseRole,
  planMcp,
  promptDir,
  release,
  STATE_TYPE,
  savedState,
  statusText,
  teamupBriefPath,
  wantedOnStart,
} from "./commander.ts";

const STATUS_KEY = "crew-commander";
const TIMEOUT_MS = 10_000;

/** cwd 先解掉软链：预渲染的文件按项目根写，经软链进来的目录也要能前缀匹配上。 */
function realCwd(cwd: string): string {
  try {
    return realpathSync(cwd);
  } catch {
    return cwd;
  }
}

/** 读 index.json；没渲染过（文件不存在）时给出可直接执行的下一步。 */
function readPromptIndex(path: string): { text: string } | { error: string } {
  try {
    return { text: readFileSync(path, "utf8") };
  } catch (e) {
    if ((e as NodeJS.ErrnoException).code === "ENOENT") {
      return { error: `no pre-rendered prompt at ${path}; run crew prompt --write` };
    }
    return { error: e instanceof Error ? e.message : String(e) };
  }
}

export default function commander(pi: ExtensionAPI) {
  // 另一份副本（pi install 的 + crew run 的 -e）已注册过：这份什么都不注册，免得 flag 冲突让 pi 起不来。
  const store = globalThis as unknown as Record<symbol, unknown>;
  if (!claimOnce(store)) return;
  pi.on("session_shutdown", async () => release(store));

  const crew = crewCommand(process.env);
  let enabled = false;
  let identity: Identity = { kind: "plain" };
  /** 本会话要注入的两段（第一次 before_agent_start 时读，session_start 清空）。 */
  let context: ContextParts | undefined;
  /** 本扩展注册过的服务器：名字 → 配置的 JSON。注册失败的也记下，免得每轮重试、重复提示。 */
  const registered = new Map<string, string>();

  pi.registerFlag("commander", {
    description: "Start in crew Commander mode (Commander rules and context in the system prompt)",
    type: "boolean",
    default: false,
  });

  async function readIdentity(ctx: ExtensionContext): Promise<Identity> {
    const name = process.env["CREW_STAFF"]?.trim();
    if (!name) return { kind: "plain" };
    const out = await pi.exec(crew, ["staff", name, "--json"], { timeout: TIMEOUT_MS, cwd: ctx.cwd });
    return { kind: "staff", name, role: out.code === 0 ? parseRole(out.stdout) : undefined };
  }

  async function readBrief(ctx: ExtensionContext): Promise<{ brief?: Brief; error?: string }> {
    try {
      const out = await pi.exec(crew, ["brief", "--json"], { timeout: TIMEOUT_MS, cwd: ctx.cwd });
      if (out.code !== 0) return { error: out.stderr.trim().split("\n")[0] || `crew brief exited with ${out.code}` };
      return { brief: JSON.parse(out.stdout) as Brief };
    } catch (e) {
      return { error: e instanceof Error ? e.message : String(e) };
    }
  }

  /** 跑一次 crew brief 刷新状态栏；在岗状态只进界面，不进上下文。 */
  async function refresh(ctx: ExtensionContext) {
    const { brief } = await readBrief(ctx);
    if (!enabled) return;
    ctx.ui.setStatus(STATUS_KEY, statusText(brief));
  }

  function turnOff(ctx: ExtensionContext) {
    enabled = false;
    ctx.ui.setStatus(STATUS_KEY, undefined);
    syncServers(ctx, []);
  }

  /**
   * 让本会话的额外 MCP 服务器与想要的一致。实测（pi 1.6.1）：session_start 注册的，第一次提问前
   * direct 工具已就绪；会话中途（/commander on）注册的在连上后的回合才有；注销后工具即不可达。提示里只写名字和 pi 的报错，不写配置（可能有 headers）。
   */
  function syncServers(ctx: ExtensionContext, wanted: McpServerEntry[]) {
    const plan = planMcp(registered, wanted);
    for (const name of plan.unregister) {
      registered.delete(name);
      try {
        pi.unregisterMcpServer(name);
      } catch {
        // 当初就没注册成（已提示过），或已被 pi 清掉：没有要撤的。
      }
    }
    for (const server of plan.register) {
      registered.set(server.name, JSON.stringify(server.config));
      try {
        pi.registerMcpServer(server.name, server.config);
      } catch (e) {
        ctx.ui.notify(
          `MCP server ${server.name} not registered (${e instanceof Error ? e.message : String(e)})`,
          "warning",
        );
      }
    }
  }

  function wantedServers(ctx: ExtensionContext): McpServerEntry[] {
    return enabled ? (sessionContext(ctx).servers ?? []) : [];
  }

  pi.on("session_start", async (_event, ctx) => {
    context = undefined;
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
    // 开局就注册：服务器在后台连接，第一次提问前 direct 工具已就绪。
    syncServers(ctx, wantedServers(ctx));
    await refresh(ctx);
  });

  // 两段和服务器清单都来自文件（预渲染目录与 teamup.md）：Commander 开着时第一次用到（session_start、
  // /commander on 或 before_agent_start）同步读一次，缓存到下一次 session_start。会话中途改了记忆或预渲染文件，下一次 session_start 才生效（PLAN §4.20）。
  function sessionContext(ctx: ExtensionContext): ContextParts {
    if (context) return context;
    const dir = promptDir(crewHome(process.env, homedir));
    const indexPath = join(dir, "prompts", "index.json");
    const result = commanderContext(identity, {
      // 经 `crew run` 上岗的会话不读 prompts/：那一份已在 `--append-system-prompt` 里。
      index:
        identity.kind === "staff"
          ? { error: "staff sessions get the Commander prompt from crew run, not from prompts/" }
          : readPromptIndex(indexPath),
      indexPath,
      resolvePrompt: (file) => join(dir, "prompts", file),
      // `crew run` 写上来的会话用 CREW_TEAMUP_BRIEF，手装扩展读同一个目录里的 teamup.md。
      teamupPath: teamupBriefPath(process.env) ?? join(dir, "teamup.md"),
      read: (path) => readFileSync(path, "utf8"),
      cwd: realCwd(ctx.cwd),
      platform: process.platform,
    });
    for (const warning of result.warnings) ctx.ui.notify(warning, "warning");
    context = result.parts;
    return context;
  }

  // 放进 section 而不是改写整份系统提示：pi 只在内容变化时补一次，不破坏缓存前缀。
  pi.on("before_agent_start", (event, ctx) => {
    syncServers(ctx, wantedServers(ctx));
    applyCommanderSections(event.systemPromptOptions, enabled ? sessionContext(ctx) : {}, enabled);
  });

  pi.on("agent_settled", async (_event, ctx) => {
    if (enabled) await refresh(ctx);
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
      syncServers(ctx, wantedServers(ctx));
      await refresh(ctx);
      ctx.ui.notify("Commander mode is on", "info");
    },
  });
}
