import assert from "node:assert/strict";
import { test } from "node:test";
import {
  applyTeamupSection,
  BRIEF_CLOSE,
  BRIEF_OPEN,
  type Brief,
  briefBlock,
  canEnable,
  claimOnce,
  crewCommand,
  LOADED_KEY,
  loadTeamupBrief,
  composeSummary,
  parseCommand,
  parseRole,
  release,
  STATE_TYPE,
  savedState,
  statusText,
  stripBrief,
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
  assert.equal(parseRole('{"name":"assistant","role":"commander"}'), "commander");
  assert.equal(parseRole('{"name":"fe-dev","role":"staff"}'), "staff");
  assert.equal(parseRole('{"name":"x","role":"boss"}'), undefined);
  assert.equal(parseRole("not json"), undefined);
  assert.equal(parseRole("null"), undefined);
});

test("canEnable: plain sessions and commanders yes, staff and unknown roles no", () => {
  assert.deepEqual(canEnable({ kind: "plain" }), { ok: true });
  assert.deepEqual(canEnable({ kind: "staff", name: "assistant", role: "commander" }), { ok: true });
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
  const boss = { kind: "staff", name: "assistant", role: "commander" } as const;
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

test("briefBlock lists every instance with task and report", () => {
  assert.equal(
    briefBlock(BRIEF),
    [
      BRIEF_OPEN,
      "On-duty staff (crew brief): 2",
      "- t14m fe-dev (fe-dev-crew) working, branch feat-x",
      "  cwd: /w/fe",
      "  task: /runs/x/task.md",
      "  report: /runs/x/report.md",
      "- t15a ? (be-dev-crew) idle",
      "  task: (none)",
      "  report: (none)",
      BRIEF_CLOSE,
    ].join("\n"),
  );
  assert.equal(
    briefBlock(undefined, "cannot run hc"),
    `${BRIEF_OPEN}\nOn-duty staff: unknown (crew brief failed: cannot run hc)\n${BRIEF_CLOSE}`,
  );
});

test("composeSummary puts the current brief first and drops the old one", () => {
  const block = briefBlock({ on_duty: [], dispatched_by: null, hidden: 0 });
  const old = `${briefBlock(BRIEF)}\n\n## Goal\nship it`;
  assert.equal(stripBrief(old), "## Goal\nship it");
  assert.equal(composeSummary(block, old), `${block}\n\n## Goal\nship it`);
  // 只认开头的块：正文里引用的标签不动。
  const quoted = `## Goal\nmention ${BRIEF_OPEN} here ${BRIEF_CLOSE}`;
  assert.equal(stripBrief(quoted), quoted);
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
  applyTeamupSection(options, TEAMUP, true);
  assert.deepEqual(options.sections, { tool_guidance: "g", [TEAMUP_SECTION]: TEAMUP });
  assert.equal(TEAMUP_SECTION, "crew_teamup");
});

test("commander_off_removes_the_teamup_section", () => {
  const options = { sections: { tool_guidance: "g", [TEAMUP_SECTION]: TEAMUP } as Record<string, string> };
  applyTeamupSection(options, TEAMUP, false);
  assert.deepEqual(options.sections, { tool_guidance: "g" });
});

test("plain_session_leaves_the_prompt_untouched", () => {
  const options = { sections: { tool_guidance: "g" } as Record<string, string> };
  applyTeamupSection(options, undefined, false);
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
  applyTeamupSection(options, missing.brief, true);
  assert.deepEqual(options.sections, {});
});
