// Commander 模式的纯函数（PLAN §4.20）：角色判断、开关状态恢复、在岗员工摘要拼装。
// 不引 pi 的包，node --test 直接跑；pi 相关的胶水在 index.ts。

/** appendEntry 的 customType：开关状态。 */
export const STATE_TYPE = "crew-commander";
/** sendMessage 的 customType：放进上下文的在岗员工一览。 */
export const BRIEF_TYPE = "crew-brief";
export const BRIEF_OPEN = "<crew-brief>";
export const BRIEF_CLOSE = "</crew-brief>";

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

/** 放进上下文和摘要开头的在岗员工块；error 是 crew brief 失败时的说明。 */
export function briefBlock(brief: Brief | undefined, error?: string): string {
  const lines = [BRIEF_OPEN];
  if (!brief) {
    lines.push(`On-duty staff: unknown (crew brief failed: ${error ?? "no output"})`);
  } else {
    lines.push(`On-duty staff (crew brief): ${brief.on_duty.length}`);
    for (const d of brief.on_duty) {
      const head = [d.address, d.staff ?? "?", d.instance ? `(${d.instance})` : "", d.status ?? ""]
        .filter((part) => part !== "")
        .join(" ");
      lines.push(`- ${head}${d.branch ? `, branch ${d.branch}` : ""}`);
      if (d.cwd) lines.push(`  cwd: ${d.cwd}`);
      lines.push(`  task: ${d.task ?? "(none)"}`);
      lines.push(`  report: ${d.report ?? "(none)"}`);
    }
  }
  lines.push(BRIEF_CLOSE);
  return lines.join("\n");
}

/** 去掉上一次摘要开头的在岗员工块，免得旧名单被当作历史再写进新摘要。 */
export function stripBrief(summary: string): string {
  const start = summary.indexOf(BRIEF_OPEN);
  const end = summary.indexOf(BRIEF_CLOSE);
  if (start !== 0 || end < 0) return summary;
  return summary.slice(end + BRIEF_CLOSE.length).replace(/^\s+/, "");
}

/** 摘要 = 当前在岗员工块 + 其余部分（pi 默认摘要）。 */
export function composeSummary(block: string, rest: string): string {
  return `${block}\n\n${stripBrief(rest)}`;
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

/** Commander 开着且有铁律段时放进 section，否则移除；别的 section 不动。 */
export function applyTeamupSection(
  options: { sections: Record<string, string> },
  brief: string | undefined,
  enabled: boolean,
): void {
  if (enabled && brief) options.sections[TEAMUP_SECTION] = brief;
  else delete options.sections[TEAMUP_SECTION];
}
