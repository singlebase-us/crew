// `/api/update`、`/api/update/latest` 的回复校验（PLAN §4.41.6）；形状不对返回 `null`，由调用方当作页面看不懂的回复。

import { request } from "./client.ts";

export interface UpdateProblem {
  error: string;
  hint: string;
}

export interface UpdateJob {
  phase: "running" | "done" | "failed";
  log: string[];
  problem: UpdateProblem | null;
}

export interface UpdateView {
  current: string;
  exe: string;
  build: string;
  updatable: boolean;
  problem: UpdateProblem | null;
  job: UpdateJob | null;
}

export interface UpdateLatest {
  current: string;
  latest: string;
  newer: boolean;
  notes: string | null;
  notes_url: string | null;
}

function record(value: unknown): Record<string, unknown> | null {
  return typeof value === "object" && value !== null && !Array.isArray(value) ? (value as Record<string, unknown>) : null;
}

function parseProblem(value: unknown): UpdateProblem | null {
  const v = record(value);
  if (v === null || typeof v.error !== "string") return null;
  return { error: v.error, hint: typeof v.hint === "string" ? v.hint : "" };
}

function parseJob(value: unknown): UpdateJob | null | undefined {
  if (value === null) return null;
  const v = record(value);
  if (v === null || (v.phase !== "running" && v.phase !== "done" && v.phase !== "failed")) return undefined;
  const result = record(v.result);
  return {
    phase: v.phase,
    log: Array.isArray(v.log) ? v.log.map(String) : [],
    problem: result === null ? null : parseProblem(result.problem),
  };
}

export function parseUpdateView(value: unknown): UpdateView | null {
  const v = record(value);
  if (v === null || typeof v.current !== "string" || typeof v.exe !== "string" || typeof v.updatable !== "boolean") return null;
  const job = parseJob(v.job ?? null);
  if (job === undefined) return null;
  return {
    current: v.current,
    exe: v.exe,
    build: typeof v.build === "string" ? v.build : "",
    updatable: v.updatable,
    problem: parseProblem(v.problem),
    job,
  };
}

export function parseUpdateLatest(value: unknown): UpdateLatest | null {
  const v = record(value);
  if (v === null || typeof v.current !== "string" || typeof v.latest !== "string" || typeof v.newer !== "boolean") return null;
  return { current: v.current, latest: v.latest, newer: v.newer, notes: typeof v.notes === "string" && new TextEncoder().encode(v.notes).length <= 16384 ? v.notes : null, notes_url: typeof v.notes_url === "string" ? v.notes_url : null };
}

function malformed(path: string): Error {
  return new Error(`crew serve sent a reply to ${path} this page does not understand`);
}

export async function getUpdate(): Promise<UpdateView> {
  const view = parseUpdateView((await request<unknown>("/api/update")).data);
  if (view === null) throw malformed("/api/update");
  return view;
}

/** serve 去取 release 清单，发布前或断网时是 502 `{error, hint}`。 */
export async function getUpdateLatest(): Promise<UpdateLatest> {
  const latest = parseUpdateLatest((await request<unknown>("/api/update/latest")).data);
  if (latest === null) throw malformed("/api/update/latest");
  return latest;
}

/** 202：任务已开始；409：已有任务，或不能更新。 */
export async function startUpdate(): Promise<UpdateView> {
  const view = parseUpdateView((await request<unknown>("/api/update", { method: "POST", body: {} })).data);
  if (view === null) throw malformed("/api/update");
  return view;
}
