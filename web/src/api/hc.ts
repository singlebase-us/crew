// herdr-core（hc）的状态、最新版本与安装（PLAN §4.37.3，ADR 0007）：三条路由只经 `api` IPC，
// 形状在这里核对一次，界面（`shell/hcInstaller.ts`）只认核对过的数据。

import { request } from "./client.ts";

/** serve 给人看的 `{error, hint}`（英文原样）。 */
export interface ServeProblem {
  error: string;
  hint: string;
}

export type HcState = "ok" | "missing" | "other" | "broken";
export type HcVia = "env" | "path" | "install_dir";

/** `HcView.job`：这个 serve 进程启动以来最近一次的安装任务。 */
export interface HcJob {
  purpose: "install" | "update";
  phase: "running" | "done" | "failed";
  log: string[];
  exitCode: number | null;
  version: string | null;
  /** 失败时是原因；成功时可以是警告（Windows 硬链接分支）。 */
  problem: ServeProblem | null;
}

/** `GET /api/hc`、`POST /api/hc/install` 的回复。 */
export interface HcView {
  state: HcState;
  version: string | null;
  path: string | null;
  via: HcVia | null;
  installable: boolean;
  problem: ServeProblem | null;
  job: HcJob | null;
}

/** `GET /api/hc/latest` 的回复。 */
export interface HcLatest {
  current: string | null;
  latest: string;
  newer: boolean;
}

const STATES: readonly string[] = ["ok", "missing", "other", "broken"];
const VIAS: readonly string[] = ["env", "path", "install_dir"];

function record(value: unknown): Record<string, unknown> | null {
  return typeof value === "object" && value !== null && !Array.isArray(value) ? (value as Record<string, unknown>) : null;
}

function text(value: unknown): string | null | undefined {
  if (value === null) return null;
  return typeof value === "string" ? value : undefined;
}

function parseProblem(value: unknown): ServeProblem | null | undefined {
  if (value === null || value === undefined) return null;
  const v = record(value);
  if (v === null || typeof v.error !== "string") return undefined;
  return { error: v.error, hint: typeof v.hint === "string" ? v.hint : "" };
}

function parseJob(value: unknown): HcJob | null | undefined {
  if (value === null || value === undefined) return null;
  const v = record(value);
  if (v === null) return undefined;
  const { purpose, phase } = v;
  if (purpose !== "install" && purpose !== "update") return undefined;
  if (phase !== "running" && phase !== "done" && phase !== "failed") return undefined;
  if (!Array.isArray(v.log)) return undefined;
  const exitCode = v.exit_code === null || v.exit_code === undefined ? null : v.exit_code;
  if (exitCode !== null && (typeof exitCode !== "number" || !Number.isInteger(exitCode))) return undefined;
  const version = v.version === undefined ? null : text(v.version);
  const problem = parseProblem(v.problem);
  if (version === undefined || problem === undefined) return undefined;
  return { purpose, phase, log: v.log.map(String), exitCode, version, problem };
}

/** 核对 `HcView`；形状不对返回 `null`（调用方当作取不到）。 */
export function parseHcView(value: unknown): HcView | null {
  const v = record(value);
  if (v === null || typeof v.state !== "string" || !STATES.includes(v.state)) return null;
  if (typeof v.installable !== "boolean") return null;
  const version = text(v.version);
  const path = text(v.path);
  const via = v.via === null ? null : typeof v.via === "string" && VIAS.includes(v.via) ? (v.via as HcVia) : undefined;
  const problem = parseProblem(v.problem);
  const job = parseJob(v.job);
  if (version === undefined || path === undefined || via === undefined || problem === undefined || job === undefined) {
    return null;
  }
  return { state: v.state as HcState, version, path, via, installable: v.installable, problem, job };
}

/** 核对 `/api/hc/latest` 的回复。 */
export function parseHcLatest(value: unknown): HcLatest | null {
  const v = record(value);
  if (v === null || typeof v.latest !== "string" || typeof v.newer !== "boolean") return null;
  const current = text(v.current);
  if (current === undefined) return null;
  return { current, latest: v.latest, newer: v.newer };
}

/** 回复形状不对：和别的接口一样当作页面看不懂的回复，抛出来由调用方显示。 */
function malformed(path: string): Error {
  return new Error(`crew serve sent a reply to ${path} this page does not understand`);
}

export async function getHc(): Promise<HcView> {
  const view = parseHcView((await request<unknown>("/api/hc")).data);
  if (view === null) throw malformed("/api/hc");
  return view;
}

/** 最长约 15 秒（serve 去取 releases.herdr.dev 的清单）；网络失败是 502 `{error, hint}`。 */
export async function getHcLatest(): Promise<HcLatest> {
  const latest = parseHcLatest((await request<unknown>("/api/hc/latest")).data);
  if (latest === null) throw malformed("/api/hc/latest");
  return latest;
}

/** 202：任务已经开始（`job.phase = "running"`），不等脚本；409：已有任务在跑，或不能装（`installable` 为假）。 */
export async function installHc(): Promise<HcView> {
  const view = parseHcView((await request<unknown>("/api/hc/install", { method: "POST", body: {} })).data);
  if (view === null) throw malformed("/api/hc/install");
  return view;
}

// 更新成功后 hc core 重启过，旧的终端流都会结束：页面内部的一个信号，由 `main.tsx` 接到会话服务的
// 「立即重连」（与 `backend-restarted` 同一入口），左栏与协作图各自重取（PLAN §4.37.4）。
// 放在 api/：shell、flow、App 都能订阅，shell 不必认识会话服务（PLAN §4.26 的依赖方向）。

const coreListeners = new Set<() => void>();

/** 订阅「hc core 重启了」；返回退订函数。 */
export function onHcCoreRestarted(handler: () => void): () => void {
  coreListeners.add(handler);
  return () => {
    coreListeners.delete(handler);
  };
}

/** 告诉订阅者 hc core 重启了（安装器在更新成功时调）。 */
export function announceHcCoreRestarted(): void {
  for (const handler of [...coreListeners]) handler();
}
