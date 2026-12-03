import assert from "node:assert/strict";
import { test } from "node:test";
import type { StaffDetail } from "../api/types.ts";
import { commanderHireBody, emptyStaffForm, formFromDetail, hireBody, profileEditBody } from "./staffFormValues.ts";

const detail: StaffDetail = {
  name: "fe-dev",
  title: "Frontend",
  agent: "claude",
  model: null,
  effort: "high",
  reviews_to: null,
  scope: "global",
  projects: [],
  skills: ["verify"],
  mcp: [],
  args: [],
  memory_entries: 0,
  memory_chars: 0,
};

test("edit body carries agent and effort", () => {
  const values = { ...formFromDetail(detail), agent: "codex" as const, effort: "max" as const };
  assert.deepEqual(profileEditBody(values), {
    agent: "codex",
    title: "Frontend",
    model: null,
    effort: "max",
    scope: "global",
    projects: [],
    reviews_to: null,
    skills: ["verify"],
    mcp: [],
    args: [],
  });
});

test("edit body sends effort null for Default, so the server drops the key", () => {
  const body = profileEditBody({ ...formFromDetail(detail), effort: null });
  assert.ok("effort" in body);
  assert.equal(body.effort, null);
});

test("detail without an effort key (older server) reads as Default", () => {
  const { effort: _dropped, ...older } = detail;
  assert.equal(formFromDetail(older as StaffDetail).effort, null);
});

test("hire body omits effort for Default and sends it otherwise", () => {
  const base = { ...emptyStaffForm("pi"), name: " qa ", title: "QA" };
  const plain = hireBody(base, "en");
  assert.equal("effort" in plain, false);
  assert.equal(plain.name, "qa");
  assert.equal(plain.agent, "pi");
  assert.equal(hireBody({ ...base, effort: "xhigh" }, "en").effort, "xhigh");
});

test("hire body carries the interface language and no template", () => {
  const body = hireBody({ ...emptyStaffForm("pi"), name: "qa", title: "QA" }, "zh-CN");
  assert.equal(body.ui_lang, "zh-CN");
  assert.equal("template" in body, false);
});

test("the Commander hire is a global pi named commander on the commander template", () => {
  assert.deepEqual(commanderHireBody("主管", "zh-CN"), {
    name: "commander",
    agent: "pi",
    title: "主管",
    scope: "global",
    template: "commander",
    ui_lang: "zh-CN",
  });
});

test("changing only the agent makes the form dirty", () => {
  const baseline = formFromDetail(detail);
  const changed = { ...baseline, agent: "pi" as const };
  assert.notDeepEqual(profileEditBody(changed), profileEditBody(baseline));
});
