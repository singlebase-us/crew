// Commander 模式的纯函数（PLAN §4.20）：角色判断、开关状态恢复、状态栏文案、读预渲染的 Commander 提示。
// 不引 pi 的包，node --test 直接跑；pi 相关的胶水在 index.ts。

import { join } from "node:path";

/** appendEntry 的 customType：开关状态。 */
export const STATE_TYPE = "crew-commander";

export type Role = "commander" | "staff";

/**
 * 同一 pi 进程里只让一份副本生效：`crew run` 给 role = commander 的员工追加的 `-e`，和用户自己
 * `pi install` 的同一扩展会各加载一次，两份都注册 `--commander` 时 pi 1.6.1 报 flag 冲突、起不来。
 * 命令行 `-e` 先于已安装的包加载，所以 crew 写出的那份先认领；释放在 session_shutdown（reload、换会话前都会发）。
 */
export const LOADED_KEY = Symbol.for("crew-pi-commander.loaded");

/** 认领成功返回 true；已被另一份副本认领返回 false，调用方什么都不注册。 */
export function claimOnce(store: Record<symbol, unknown>): boolean {
  if (store[LOADED_KEY]) return false;
  store[LOADED_KEY] = true;
  return true;
}

export function release(store: Record<symbol, unknown>): void {
  delete store[LOADED_KEY];
}

/** 调用的 crew：`crew run` 经 CREW_BIN 交来自身的绝对路径（不依赖 PATH 上是哪个 crew），没有时退回 PATH 上的 `crew`。 */
export function crewCommand(env: Record<string, string | undefined>): string {
  return env["CREW_BIN"]?.trim() || "crew";
}

/** `crew brief --json` 的一项；hc 没给的字段是 null。 */
export interface OnDuty {
  address: string;
  instance: string | null;
  staff: string | null;
  status: string | null;
  cwd: string | null;
  task: string | null;
  report: string | null;
  branch: string | null;
  /** `parent` 为空，或 parent 终端已不在线：轮换前的旧会话留下的实例。 */
  orphan: boolean;
}

export interface Brief {
  on_duty: OnDuty[];
  /** 按派活关系过滤时调用者终端；`--all` 时为 null。 */
  dispatched_by: string | null;
  /** 被派活关系滤掉的实例数（`--all` 时 0）。 */
  hidden: number;
}

/** 从 `crew staff <name> --json` 的输出取 role；读不出来返回 undefined。缺省 role 由 crew 补成 staff。 */
export function parseRole(staffJson: string): Role | undefined {
  try {
    const value: unknown = JSON.parse(staffJson);
    const role = (value as { role?: unknown } | null)?.role;
    return role === "commander" || role === "staff" ? role : undefined;
  } catch {
    return undefined;
  }
}

/** 本会话的身份：不是经 `crew run` 启动的（没有 CREW_STAFF），或员工名加查到的 role（查不到为 undefined）。 */
export type Identity = { kind: "plain" } | { kind: "staff"; name: string; role: Role | undefined };

export type Decision = { ok: true } | { ok: false; reason: string };

/** 能否开启：没有员工身份的普通 pi 会话可以手动开；员工会话只有 role = commander 才行，查不到 role 时拒绝。 */
export function canEnable(identity: Identity): Decision {
  if (identity.kind === "plain" || identity.role === "commander") return { ok: true };
  if (identity.role === "staff") {
    return {
      ok: false,
      reason: `Commander mode is off: this is a session of staff member ${identity.name} (role = staff); only a role = "commander" staff member can turn it on`,
    };
  }
  return {
    ok: false,
    reason: `Commander mode is off: cannot read the role of staff member ${identity.name}; check crew staff ${identity.name} --json`,
  };
}

interface EntryLike {
  type: string;
  customType?: string;
  data?: unknown;
}

/** 当前分支上最后一次保存的开关；没保存过为 undefined。 */
export function savedState(branch: readonly EntryLike[]): boolean | undefined {
  let saved: boolean | undefined;
  for (const entry of branch) {
    if (entry.type !== "custom" || entry.customType !== STATE_TYPE) continue;
    const enabled = (entry.data as { enabled?: unknown } | undefined)?.enabled;
    if (typeof enabled === "boolean") saved = enabled;
  }
  return saved;
}

/** 会话开始时想要的开关：--commander 优先，其次 session 里保存的，最后 role = commander 自动开。是否允许另由 canEnable 判断。 */
export function wantedOnStart(flag: boolean, saved: boolean | undefined, identity: Identity): boolean {
  if (flag) return true;
  if (saved !== undefined) return saved;
  return identity.kind === "staff" && identity.role === "commander";
}

/** 状态栏文字。brief 拿不到时只显示 Commander。 */
export function statusText(brief: Brief | undefined): string {
  return brief ? `Commander · ${brief.on_duty.length} on duty` : "Commander";
}

/** /commander 的参数：空或 on 开启，off 关闭，status 只看状态。 */
export function parseCommand(args: string): "on" | "off" | "status" | undefined {
  const word = args.trim().toLowerCase();
  if (word === "" || word === "on") return "on";
  if (word === "off" || word === "status") return word;
  return undefined;
}

/** 系统提示里放 teamup 铁律段的 section 名（pi 按名字比对，只在内容变化时补一次）。 */
export const TEAMUP_SECTION = "crew_teamup";

/** 系统提示里放预渲染 Commander 提示的 section 名。 */
export const COMMANDER_SECTION = "crew_commander";

/** 预渲染目录 `<CREW_HOME>/cache/pi-commander/`：crew 侧 `launch::commander_prompt` 写这里。 */
export function promptDir(crewHome: string): string {
  return join(crewHome, "cache", "pi-commander");
}

/** 数据目录：`CREW_HOME` 优先，否则 `<家目录>/.crew`（与 crew 的 CrewHome::resolve 相同的两步）。 */
export function crewHome(env: Record<string, string | undefined>, homeDir: () => string): string {
  const fromEnv = env["CREW_HOME"]?.trim();
  return fromEnv || join(homeDir(), ".crew");
}

/** `index.json` 里的一份预渲染文件；渲染失败时 `file` 为 null 并带 `error`。 */
export interface PromptEntry {
  root: string | null;
  file: string | null;
  error?: string | null;
}

export interface CommanderPrompts {
  staff: string;
  prompts: PromptEntry[];
  /** 解析好的额外 MCP 服务器（不含 `crew` 记忆服务器）；旧 crew 写的 index.json 没有这个字段。 */
  mcp?: unknown;
  /** crew 解析服务器失败的原因；此时没有 `mcp`。 */
  mcp_error?: string | null;
}

/** 一个要注册的服务器：`config` 原样交给 `pi.registerMcpServer`，与 `crew run` 写的扩展相同。 */
export interface McpServerEntry {
  name: string;
  config: Record<string, unknown>;
}

/** crew 写出的 `prompts/index.json`（格式见 PLAN §4.20「文件布局」）。 */
export interface PromptIndex {
  format: number;
  commanders: CommanderPrompts[];
}

/** 本扩展认识的 `index.json` 格式；不认识的只提示更新 crew，不猜字段。 */
export const PROMPT_FORMAT = 1;

type ParsedIndex = { ok: true; index: PromptIndex } | { ok: false; reason: string };

/** 解析 `index.json` 的文本；不是 JSON、不是本扩展认识的格式、缺 commanders 都给出原因。 */
function parseIndex(text: string, path: string): ParsedIndex {
  let value: unknown;
  try {
    value = JSON.parse(text);
  } catch (e) {
    return { ok: false, reason: `${path} is not valid JSON (${e instanceof Error ? e.message : String(e)})` };
  }
  const index = value as Partial<PromptIndex> | null;
  if (index?.format !== PROMPT_FORMAT) {
    return {
      ok: false,
      reason: `${path} has format ${String(index?.format)}; update crew (this extension reads format ${PROMPT_FORMAT})`,
    };
  }
  if (!Array.isArray(index.commanders)) return { ok: false, reason: `${path} has no commanders array` };
  return { ok: true, index: { format: index.format, commanders: index.commanders } };
}

/** 比较用的路径分量：`/` 与 `\` 等同；Windows 不区分大小写。 */
function components(path: string, windows: boolean): string[] {
  const parts = path.split(/[\\/]+/).filter((part) => part !== "");
  return windows ? parts.map((part) => part.toLowerCase()) : parts;
}

/** root 等于 cwd 或是 cwd 的上级目录（按路径分量比较，不看磁盘）。 */
function contains(root: string, cwd: string, windows: boolean): boolean {
  const outer = components(root, windows);
  const inner = components(cwd, windows);
  if (outer.length > inner.length) return false;
  return outer.every((part, i) => part === inner[i]);
}

export type PickResult = { ok: true; staff: string; entry: PromptEntry } | { ok: false; reason: string };

/**
 * 按 cwd 选该注入哪份预渲染提示（PLAN §4.20「按 cwd 选文件」）：只有一个 commander 的
 * 项目根覆盖 cwd（或它有 root = null 的一份）时用它，取 root 最长的那条。不重写项目识别，
 * 只做前缀比较：worktree 之类不在项目根下的目录退回 `_.md`。
 */
export function pickPrompt(index: PromptIndex, cwd: string, platform: string): PickResult {
  const windows = platform === "win32";
  const matched = matchCommander(index, cwd, windows);
  if (!matched.ok) return matched;
  const { commander } = matched;
  let best: PromptEntry | undefined;
  for (const entry of commander.prompts) {
    if (entry.root !== null && !contains(entry.root, cwd, windows)) continue;
    // root 最长者优先；同样是 null 时取第一条。
    if (best === undefined || (entry.root ?? "").length > (best.root ?? "").length) best = entry;
  }
  if (!best) return { ok: false, reason: "no commander is available here" };
  if (best.file === null) {
    return { ok: false, reason: best.error ?? "no pre-rendered prompt for this directory" };
  }
  return { ok: true, staff: commander.staff, entry: best };
}

type Matched = { ok: true; commander: CommanderPrompts } | { ok: false; reason: string };

/** cwd 下唯一可用的 commander（有一份 root 为 null 或覆盖 cwd 的提示）。 */
function matchCommander(index: PromptIndex, cwd: string, windows: boolean): Matched {
  const candidates: CommanderPrompts[] = [];
  for (const commander of index.commanders) {
    if (!Array.isArray(commander.prompts)) continue;
    const matched = commander.prompts.some((entry) => entry.root === null || contains(entry.root, cwd, windows));
    if (matched) candidates.push(commander);
  }
  if (candidates.length === 0) return { ok: false, reason: "no commander is available here" };
  if (candidates.length > 1) {
    const names = candidates.map((candidate) => candidate.staff).join(", ");
    return {
      ok: false,
      reason: `more than one commander is available here (${names}); limit their projects in profile.toml`,
    };
  }
  return { ok: true, commander: candidates[0] as CommanderPrompts };
}

/** 一个 commander 要注册的服务器；格式不对的条目跳过并提示（不回显配置：里面可能有 headers）。 */
export function commanderServers(commander: CommanderPrompts): { servers: McpServerEntry[]; warnings: string[] } {
  const warnings: string[] = [];
  if (commander.mcp_error) {
    warnings.push(
      `MCP servers of ${commander.staff} not registered (${commander.mcp_error}); fix it, run crew prompt --write, then /reload`,
    );
    return { servers: [], warnings };
  }
  if (commander.mcp === undefined) return { servers: [], warnings };
  if (!Array.isArray(commander.mcp)) {
    warnings.push(`MCP servers of ${commander.staff} not registered (mcp in index.json is not an array); run crew prompt --write`);
    return { servers: [], warnings };
  }
  const servers: McpServerEntry[] = [];
  for (const item of commander.mcp as unknown[]) {
    const entry = item as Partial<McpServerEntry> | null;
    const config = entry?.config;
    if (typeof entry?.name !== "string" || typeof config !== "object" || config === null || Array.isArray(config)) {
      warnings.push(`an MCP server of ${commander.staff} was skipped (malformed entry in index.json); run crew prompt --write`);
      continue;
    }
    servers.push({ name: entry.name, config: config as Record<string, unknown> });
  }
  return { servers, warnings };
}

/**
 * 已注册的（名字 → 配置的 JSON）对比想要的，算出要注销和要（重新）注册的。配置变了就重新注册：
 * pi 对同名再注册是替换。
 */
export function planMcp(
  registered: ReadonlyMap<string, string>,
  wanted: readonly McpServerEntry[],
): { register: McpServerEntry[]; unregister: string[] } {
  const names = new Set(wanted.map((server) => server.name));
  const unregister = [...registered.keys()].filter((name) => !names.has(name));
  const register = wanted.filter((server) => registered.get(server.name) !== JSON.stringify(server.config));
  return { register, unregister };
}

export interface ContextParts {
  commander?: string;
  teamup?: string;
  /** 直接 `pi --commander` 时要注册的额外 MCP 服务器；经 `crew run` 上岗时没有（那边的扩展已注册）。 */
  servers?: McpServerEntry[];
}

export interface ContextFiles {
  /** 直接 `pi --commander` 时要读的 `index.json`：读到了给文本，否则给读不出的原因。 */
  index: { text: string } | { error: string };
  indexPath: string;
  /** 把条目里的相对文件名（相对 `prompts/`）变成绝对路径。 */
  resolvePrompt: (file: string) => string;
  teamupPath: string;
  read: (path: string) => string;
  /** 已 realpath 的 cwd。 */
  cwd: string;
  platform: string;
}

export interface ContextResult {
  parts: ContextParts;
  /** 给用户的提示，每条一次；调用方用 ui.notify 打 warning。 */
  warnings: string[];
}

/**
 * 第一次 `before_agent_start` 时算一次：经 `crew run` 上岗的会话（CREW_STAFF 非空）不读 `prompts/`，
 * 那一份已经在 `--append-system-prompt` 里；直接 `pi --commander` 才按 cwd 选预渲染的文件。
 * 铁律段两种会话都读。出错时只提示，不注入 `crew_commander`。
 */
export function commanderContext(identity: Identity, files: ContextFiles): ContextResult {
  const parts: ContextParts = {};
  const warnings: string[] = [];
  const teamup = loadTeamupBrief(files.teamupPath, files.read);
  if (teamup.error) warnings.push(`Commander rules not injected (${teamup.error})`);
  if (teamup.brief) parts.teamup = teamup.brief;
  if (identity.kind === "staff") return { parts, warnings };

  if ("error" in files.index) {
    warnings.push(`Commander context not injected (${files.index.error})`);
    return { parts, warnings };
  }
  const parsed = parseIndex(files.index.text, files.indexPath);
  if (!parsed.ok) {
    warnings.push(`Commander context not injected (${parsed.reason})`);
    return { parts, warnings };
  }
  // 服务器跟着 commander 走，不跟着这一份提示：提示渲染失败（超限）时照样注册。
  const matched = matchCommander(parsed.index, files.cwd, files.platform === "win32");
  if (matched.ok) {
    const { servers, warnings: skipped } = commanderServers(matched.commander);
    warnings.push(...skipped);
    if (servers.length > 0) parts.servers = servers;
  }
  const picked = pickPrompt(parsed.index, files.cwd, files.platform);
  if (!picked.ok) {
    warnings.push(`Commander context not injected (${picked.reason})`);
    return { parts, warnings };
  }
  const path = files.resolvePrompt(picked.entry.file as string);
  try {
    const text = files.read(path).trim();
    if (text === "") warnings.push(`Commander context not injected (${path} is empty)`);
    else parts.commander = text;
  } catch (e) {
    warnings.push(`Commander context not injected (${e instanceof Error ? e.message : String(e)})`);
  }
  return { parts, warnings };
}

/** 设或删两个 section；Commander 关着时都删掉，别的 section 不动。 */
export function applyCommanderSections(
  options: { sections: Record<string, string> },
  parts: ContextParts,
  enabled: boolean,
): void {
  if (enabled && parts.commander) options.sections[COMMANDER_SECTION] = parts.commander;
  else delete options.sections[COMMANDER_SECTION];
  if (enabled && parts.teamup) options.sections[TEAMUP_SECTION] = parts.teamup;
  else delete options.sections[TEAMUP_SECTION];
}

/** 铁律段文件的路径：`crew run` 经 CREW_TEAMUP_BRIEF 交来；手装的扩展没有它，就不注入。 */
export function teamupBriefPath(env: Record<string, string | undefined>): string | undefined {
  return env["CREW_TEAMUP_BRIEF"]?.trim() || undefined;
}

/** 读铁律段；读不到或是空文件时给出原因，由调用方提示一次，不注入。 */
export function loadTeamupBrief(path: string, read: (path: string) => string): { brief?: string; error?: string } {
  try {
    const brief = read(path).trim();
    return brief ? { brief } : { error: `${path} is empty` };
  } catch (e) {
    return { error: e instanceof Error ? e.message : String(e) };
  }
}
