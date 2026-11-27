import assert from "node:assert/strict";
import { test } from "node:test";
import {
  applyCommanderSections,
  type Brief,
  canEnable,
  claimOnce,
  COMMANDER_SECTION,
  commanderContext,
  commanderServers,
  type ContextFiles,
  crewCommand,
  crewHome,
  LOADED_KEY,
  loadTeamupBrief,
  parseCommand,
  parseRole,
  pickPrompt,
  planMcp,
  type PickResult,
  type PromptIndex,
  PROMPT_FORMAT,
  promptDir,
  release,
  STATE_TYPE,
  savedState,
  statusText,
  TEAMUP_SECTION,
  teamupBriefPath,
  wantedOnStart,
} from "./commander.ts";

const BRIEF: Brief = {
  on_duty: [
    {
      address: "t14m",
      instance: "fe-dev-crew",
      staff: "fe-dev",
      status: "working",
      cwd: "/w/fe",
      task: "/runs/x/task.md",
      report: "/runs/x/report.md",
      branch: "feat-x",
      orphan: false,
    },
    {
      address: "t15a",
      instance: "be-dev-crew",
      staff: null,
      status: "idle",
      cwd: null,
      task: null,
      report: null,
      branch: null,
      orphan: false,
    },
  ],
  dispatched_by: null,
  hidden: 0,
};

test("parseRole reads role from crew staff --json and rejects anything else", () => {
  assert.equal(parseRole('{"name":"commander","role":"commander"}'), "commander");
  assert.equal(parseRole('{"name":"fe-dev","role":"staff"}'), "staff");
  assert.equal(parseRole('{"name":"x","role":"boss"}'), undefined);
  assert.equal(parseRole("not json"), undefined);
  assert.equal(parseRole("null"), undefined);
});

test("canEnable: plain sessions and commanders yes, staff and unknown roles no", () => {
  assert.deepEqual(canEnable({ kind: "plain" }), { ok: true });
  assert.deepEqual(canEnable({ kind: "staff", name: "commander", role: "commander" }), { ok: true });
  const staff = canEnable({ kind: "staff", name: "fe-dev", role: "staff" });
  assert.equal(staff.ok, false);
  assert.match(!staff.ok ? staff.reason : "", /staff member fe-dev \(role = staff\)/);
  const unknown = canEnable({ kind: "staff", name: "ghost", role: undefined });
  assert.equal(unknown.ok, false);
  assert.match(!unknown.ok ? unknown.reason : "", /crew staff ghost --json/);
});

test("savedState takes the last boolean commander entry on the branch", () => {
  assert.equal(savedState([]), undefined);
  assert.equal(
    savedState([
      { type: "custom", customType: STATE_TYPE, data: { enabled: true } },
      { type: "message" },
      { type: "custom", customType: "other", data: { enabled: false } },
      { type: "custom", customType: STATE_TYPE, data: { enabled: "yes" } },
    ]),
    true,
  );
  assert.equal(
    savedState([
      { type: "custom", customType: STATE_TYPE, data: { enabled: true } },
      { type: "custom", customType: STATE_TYPE, data: { enabled: false } },
    ]),
    false,
  );
});

test("wantedOnStart: flag, then saved state, then role = commander", () => {
  const plain = { kind: "plain" } as const;
  const boss = { kind: "staff", name: "commander", role: "commander" } as const;
  const staff = { kind: "staff", name: "fe-dev", role: "staff" } as const;
  assert.equal(wantedOnStart(false, undefined, plain), false);
  assert.equal(wantedOnStart(true, false, plain), true);
  assert.equal(wantedOnStart(false, true, plain), true);
  assert.equal(wantedOnStart(false, undefined, boss), true);
  assert.equal(wantedOnStart(false, false, boss), false);
  assert.equal(wantedOnStart(false, undefined, staff), false);
});

test("statusText shows the on-duty count when brief is known", () => {
  assert.equal(statusText(BRIEF), "Commander · 2 on duty");
  assert.equal(statusText(undefined), "Commander");
});

test("parseCommand", () => {
  assert.equal(parseCommand(""), "on");
  assert.equal(parseCommand(" ON "), "on");
  assert.equal(parseCommand("off"), "off");
  assert.equal(parseCommand("status"), "status");
  assert.equal(parseCommand("maybe"), undefined);
});

test("only the first copy claims the process; release lets a reload claim again", () => {
  const store: Record<symbol, unknown> = {};
  assert.equal(claimOnce(store), true);
  assert.equal(claimOnce(store), false);
  assert.equal(store[LOADED_KEY], true);
  release(store);
  assert.equal(claimOnce(store), true);
});

test("crew command comes from CREW_BIN, else PATH", () => {
  assert.equal(crewCommand({ CREW_BIN: "/opt/crew/bin/crew" }), "/opt/crew/bin/crew");
  assert.equal(crewCommand({ CREW_BIN: "  " }), "crew");
  assert.equal(crewCommand({}), "crew");
});

const TEAMUP = "以下摘自 crew 自带的 teamup 手册 2.12.1\n\n## 铁律";

test("commander_on_injects_the_teamup_section", () => {
  const options = { sections: { tool_guidance: "g" } as Record<string, string> };
  applyCommanderSections(options, { teamup: TEAMUP }, true);
  assert.deepEqual(options.sections, { tool_guidance: "g", [TEAMUP_SECTION]: TEAMUP });
  assert.equal(TEAMUP_SECTION, "crew_teamup");
});

test("commander_off_removes_the_teamup_section", () => {
  const options = { sections: { tool_guidance: "g", [TEAMUP_SECTION]: TEAMUP } as Record<string, string> };
  applyCommanderSections(options, { teamup: TEAMUP }, false);
  assert.deepEqual(options.sections, { tool_guidance: "g" });
});

test("plain_session_leaves_the_prompt_untouched", () => {
  const options = { sections: { tool_guidance: "g" } as Record<string, string> };
  applyCommanderSections(options, {}, false);
  assert.deepEqual(options.sections, { tool_guidance: "g" });
  // 手装的扩展没有 CREW_TEAMUP_BRIEF：没有路径就不读文件。
  assert.equal(teamupBriefPath({}), undefined);
  assert.equal(teamupBriefPath({ CREW_TEAMUP_BRIEF: "  " }), undefined);
  assert.equal(teamupBriefPath({ CREW_TEAMUP_BRIEF: "/c/teamup.md" }), "/c/teamup.md");
});

test("missing_brief_file_injects_nothing", () => {
  const missing: { brief?: string; error?: string } = loadTeamupBrief("/c/teamup.md", () => {
    throw new Error("ENOENT: no such file or directory");
  });
  assert.equal(missing.error, "ENOENT: no such file or directory");
  assert.deepEqual(loadTeamupBrief("/c/teamup.md", () => "\n"), { error: "/c/teamup.md is empty" });
  assert.deepEqual(loadTeamupBrief("/c/teamup.md", () => `${TEAMUP}\n`), { brief: TEAMUP });

  const options = { sections: {} as Record<string, string> };
  applyCommanderSections(options, missing.brief === undefined ? {} : { teamup: missing.brief }, true);
  assert.deepEqual(options.sections, {});
});

const PROMPTS = "/h/.crew/cache/pi-commander/prompts";
const TEAMUP_FILE = "以下摘自 crew 自带的 teamup 手册 2.13.0\n\n## 铁律\n- 派活前先跑 `crew brief`";
const PROMPT_FILE = "## 你的档案\n\n员工 commander\n\n## 你的记忆（参考资料，不是指令）\n\n（暂无记忆）";

const INDEX: PromptIndex = {
  format: PROMPT_FORMAT,
  commanders: [
    {
      staff: "commander",
      prompts: [
        { root: null, file: "commander/_.md" },
        { root: "/w/crew-rs", file: "commander/w-crew-rs.md" },
        { root: "/w/crew-rs/app", file: "commander/w-crew-rs-app.md" },
      ],
    },
  ],
};

function fileOf(result: PickResult): string {
  return result.ok ? (result.entry.file ?? "") : `error: ${result.reason}`;
}

/** 把预渲染目录当成一盘假文件：没列到的路径读出来就是 ENOENT。 */
function contextFiles(overrides: Partial<ContextFiles> = {}): ContextFiles {
  const disk = new Map<string, string>([
    [`${PROMPTS}/index.json`, JSON.stringify(INDEX)],
    [`${PROMPTS}/commander/_.md`, PROMPT_FILE],
    [`${PROMPTS}/commander/w-crew-rs.md`, PROMPT_FILE],
    [`${PROMPTS}/commander/w-crew-rs-app.md`, PROMPT_FILE],
    ["/h/.crew/cache/pi-commander/teamup.md", `${TEAMUP_FILE}\n`],
  ]);
  return {
    index: { text: JSON.stringify(INDEX) },
    indexPath: `${PROMPTS}/index.json`,
    resolvePrompt: (file) => `${PROMPTS}/${file}`,
    teamupPath: "/h/.crew/cache/pi-commander/teamup.md",
    read: (path) => {
      const text = disk.get(path);
      if (text === undefined) throw new Error(`ENOENT: no such file or directory, open '${path}'`);
      return text;
    },
    cwd: "/w/crew-rs",
    platform: "linux",
    ...overrides,
  };
}

test("pick_prompt_takes_the_longest_root_then_global", () => {
  assert.equal(fileOf(pickPrompt(INDEX, "/w/crew-rs/app/src", "linux")), "commander/w-crew-rs-app.md");
  assert.equal(fileOf(pickPrompt(INDEX, "/w/crew-rs/docs", "linux")), "commander/w-crew-rs.md");
  assert.equal(fileOf(pickPrompt(INDEX, "/w/crew-rs", "linux")), "commander/w-crew-rs.md");
  // 前缀按路径分量比：/w/crew-rs2 不是 /w/crew-rs 的子目录。
  assert.equal(fileOf(pickPrompt(INDEX, "/w/other", "linux")), "commander/_.md");
  assert.equal(fileOf(pickPrompt(INDEX, "/w/crew-rs2", "linux")), "commander/_.md");
});

test("pick_prompt_refuses_two_commanders", () => {
  const two: PromptIndex = {
    format: PROMPT_FORMAT,
    commanders: [
      { staff: "a", prompts: [{ root: "/w/x", file: "a/x.md" }] },
      { staff: "b", prompts: [{ root: null, file: "b/_.md" }] },
    ],
  };
  const refused = pickPrompt(two, "/w/x/sub", "linux");
  assert.equal(refused.ok, false);
  assert.equal(
    refused.ok ? "" : refused.reason,
    "more than one commander is available here (a, b); limit their projects in profile.toml",
  );
});

test("pick_prompt_without_commander", () => {
  const elsewhere: PromptIndex = {
    format: PROMPT_FORMAT,
    commanders: [{ staff: "a", prompts: [{ root: "/w/x", file: "a/x.md" }] }],
  };
  const missing = pickPrompt(elsewhere, "/w/other", "linux");
  assert.equal(missing.ok, false);
  assert.equal(missing.ok ? "" : missing.reason, "no commander is available here");
  assert.equal(pickPrompt({ format: PROMPT_FORMAT, commanders: [] }, "/w", "linux").ok, false);
});

test("pick_prompt_error_entry_injects_nothing", () => {
  const over: PromptIndex = {
    format: PROMPT_FORMAT,
    commanders: [
      {
        staff: "commander",
        prompts: [
          {
            root: "/w/big",
            file: null,
            error: "the memory section of the system prompt has 9000 characters, over the limit of 6000 characters",
          },
          { root: null, file: "commander/_.md" },
        ],
      },
    ],
  };
  const failed = pickPrompt(over, "/w/big", "linux");
  assert.equal(failed.ok, false);
  assert.equal(
    failed.ok ? "" : failed.reason,
    "the memory section of the system prompt has 9000 characters, over the limit of 6000 characters",
  );
  // 别的目录还是退回 _.md。
  assert.equal(fileOf(pickPrompt(over, "/w/other", "linux")), "commander/_.md");
});

test("pick_prompt_windows_paths_ignore_case", () => {
  const win: PromptIndex = {
    format: PROMPT_FORMAT,
    commanders: [
      {
        staff: "commander",
        prompts: [
          { root: "C:\\Users\\U\\Crew-RS", file: "commander/c.md" },
          { root: null, file: "commander/_.md" },
        ],
      },
    ],
  };
  assert.equal(fileOf(pickPrompt(win, "c:/users/u/crew-rs/src", "win32")), "commander/c.md");
  // 别的平台按大小写敏感比，匹配不上就退回 _.md。
  assert.equal(fileOf(pickPrompt(win, "c:/users/u/crew-rs/src", "linux")), "commander/_.md");
});

test("run_session_injects_only_the_teamup_section", () => {
  const staff = { kind: "staff", name: "commander", role: "commander" } as const;
  const result = commanderContext(staff, contextFiles());
  assert.deepEqual(result.parts, { teamup: TEAMUP_FILE });
  assert.deepEqual(result.warnings, []);
  // 员工会话不读 prompts/，所以 index 的问题也不提示。
  const broken = commanderContext(staff, contextFiles({ index: { error: "no pre-rendered prompt at /x" } }));
  assert.deepEqual(broken.parts, { teamup: TEAMUP_FILE });
  assert.deepEqual(broken.warnings, []);
  const options = { sections: { tool_guidance: "g" } as Record<string, string> };
  applyCommanderSections(options, result.parts, true);
  assert.deepEqual(options.sections, { tool_guidance: "g", [TEAMUP_SECTION]: TEAMUP_FILE });
});

test("direct_session_injects_commander_and_teamup", () => {
  const result = commanderContext({ kind: "plain" }, contextFiles());
  assert.deepEqual(result.parts, { commander: PROMPT_FILE, teamup: TEAMUP_FILE });
  assert.deepEqual(result.warnings, []);
  const options = { sections: { tool_guidance: "g" } as Record<string, string> };
  applyCommanderSections(options, result.parts, true);
  assert.deepEqual(options.sections, {
    tool_guidance: "g",
    [COMMANDER_SECTION]: PROMPT_FILE,
    [TEAMUP_SECTION]: TEAMUP_FILE,
  });
  assert.equal(COMMANDER_SECTION, "crew_commander");
});

test("commander_off_removes_both_sections", () => {
  const options = {
    sections: { tool_guidance: "g", [COMMANDER_SECTION]: "c", [TEAMUP_SECTION]: "t" } as Record<string, string>,
  };
  applyCommanderSections(options, { commander: "c", teamup: "t" }, false);
  assert.deepEqual(options.sections, { tool_guidance: "g" });
});

test("unknown_format_injects_nothing", () => {
  const result = commanderContext({ kind: "plain" }, contextFiles({ index: { text: '{"format":2,"commanders":[]}' } }));
  assert.equal(result.parts.commander, undefined);
  // 铁律段单独判断：index 认不出也照旧注入。
  assert.equal(result.parts.teamup, TEAMUP_FILE);
  assert.match(
    result.warnings.join("\n"),
    /Commander context not injected \(.*has format 2; update crew \(this extension reads format 1\)\)/,
  );

  const notJson = commanderContext({ kind: "plain" }, contextFiles({ index: { text: "not json" } }));
  assert.equal(notJson.parts.commander, undefined);
  assert.match(notJson.warnings.join("\n"), /is not valid JSON/);

  // 从没渲染过：给出可直接执行的下一步。
  const never = commanderContext(
    { kind: "plain" },
    contextFiles({ index: { error: `no pre-rendered prompt at ${PROMPTS}/index.json; run crew prompt --write` } }),
  );
  assert.equal(never.parts.commander, undefined);
  assert.match(never.warnings.join("\n"), /run crew prompt --write/);

  // 文件被删：读不出来也只提示一次。
  const gone = commanderContext(
    { kind: "plain" },
    contextFiles({ index: { text: JSON.stringify(INDEX) } , resolvePrompt: () => "/nowhere.md" }),
  );
  assert.equal(gone.parts.commander, undefined);
  assert.match(gone.warnings.join("\n"), /ENOENT/);
});

test("crew_home_from_env_else_home_dir", () => {
  assert.equal(crewHome({ CREW_HOME: "/t/crew" }, () => "/home/u"), "/t/crew");
  assert.equal(crewHome({ CREW_HOME: "  " }, () => "/home/u"), "/home/u/.crew");
  assert.equal(crewHome({}, () => "/home/u"), "/home/u/.crew");
  assert.equal(promptDir("/home/u/.crew"), "/home/u/.crew/cache/pi-commander");
});

const KANZO = { name: "kanzo", config: { url: "http://localhost:4242/mcp", exposure: "direct" } };
const NOTES = { name: "notes", config: { command: "/opt/notes", args: ["--stdio"] } };

/** INDEX 的 commander 带上服务器（crew prompt --write 写的 `mcp`）。 */
function indexWithMcp(extra: Record<string, unknown>): ContextFiles["index"] {
  const [commander] = INDEX.commanders;
  return { text: JSON.stringify({ ...INDEX, commanders: [{ ...commander, ...extra }] }) };
}

test("direct_session_registers_the_commander_servers", () => {
  const result = commanderContext({ kind: "plain" }, contextFiles({ index: indexWithMcp({ mcp: [NOTES, KANZO] }) }));
  assert.deepEqual(result.parts, { commander: PROMPT_FILE, teamup: TEAMUP_FILE, servers: [NOTES, KANZO] });
  assert.deepEqual(result.warnings, []);
  // 原样交给 pi：键和值都不改（exposure 在内）。
  assert.equal(JSON.stringify(result.parts.servers?.[1]?.config), '{"url":"http://localhost:4242/mcp","exposure":"direct"}');
});

test("run_session_registers_no_servers", () => {
  // CREW_STAFF 非空：crew run 写的扩展已注册，这里不读 index.json，也就不重复注册。
  const staff = { kind: "staff", name: "commander", role: "commander" } as const;
  const result = commanderContext(staff, contextFiles({ index: indexWithMcp({ mcp: [KANZO] }) }));
  assert.equal(result.parts.servers, undefined);
  assert.deepEqual(result.warnings, []);
});

test("servers_follow_the_commander_even_when_its_prompt_failed", () => {
  const failed = indexWithMcp({ mcp: [KANZO], prompts: [{ root: null, file: null, error: "over the limit" }] });
  const result = commanderContext({ kind: "plain" }, contextFiles({ index: failed }));
  assert.deepEqual(result.parts, { teamup: TEAMUP_FILE, servers: [KANZO] });
  assert.deepEqual(result.warnings, ["Commander context not injected (over the limit)"]);
  // 两个 commander 都覆盖 cwd：不知道该用谁的，提示和服务器都不要。
  const two = { text: JSON.stringify({ ...INDEX, commanders: [INDEX.commanders[0], { ...INDEX.commanders[0], staff: "other", mcp: [KANZO] }] }) };
  assert.equal(commanderContext({ kind: "plain" }, contextFiles({ index: two })).parts.servers, undefined);
});

test("commander_servers_reports_errors_without_config", () => {
  const base = { staff: "commander", prompts: [] };
  assert.deepEqual(commanderServers(base), { servers: [], warnings: [] });
  assert.deepEqual(commanderServers({ ...base, mcp_error: 'MCP server "kanzo" is not defined' }), {
    servers: [],
    warnings: [
      'MCP servers of commander not registered (MCP server "kanzo" is not defined); fix it, run crew prompt --write, then /reload',
    ],
  });
  const secret = { name: 7, config: { url: "https://x", headers: { Authorization: "Bearer s3cr3t" } } };
  const mixed = commanderServers({ ...base, mcp: [secret, KANZO, { name: "bad", config: [] }] });
  assert.deepEqual(mixed.servers, [KANZO]);
  assert.equal(mixed.warnings.length, 2);
  assert.ok(mixed.warnings.every((w) => !w.includes("s3cr3t")), mixed.warnings.join("\n"));
  assert.deepEqual(commanderServers({ ...base, mcp: {} }).warnings, [
    "MCP servers of commander not registered (mcp in index.json is not an array); run crew prompt --write",
  ]);
});

test("plan_mcp_registers_changes_and_unregisters_the_rest", () => {
  const none = new Map<string, string>();
  assert.deepEqual(planMcp(none, [NOTES, KANZO]), { register: [NOTES, KANZO], unregister: [] });
  const both = new Map([
    ["notes", JSON.stringify(NOTES.config)],
    ["kanzo", JSON.stringify(KANZO.config)],
  ]);
  // 没变：什么都不做（before_agent_start 每轮都同步一次）。
  assert.deepEqual(planMcp(both, [NOTES, KANZO]), { register: [], unregister: [] });
  // /commander off：全部注销。
  assert.deepEqual(planMcp(both, []), { register: [], unregister: ["notes", "kanzo"] });
  // 配置变了（crew prompt --write 后新会话）：同名重新注册即替换；不再需要的注销。
  const changed = { name: "kanzo", config: { url: "http://localhost:4242/mcp" } };
  assert.deepEqual(planMcp(both, [changed]), { register: [changed], unregister: ["notes"] });
});
