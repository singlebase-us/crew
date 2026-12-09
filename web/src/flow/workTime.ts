// 协作图节点上的工作时长（PLAN §4.38）：纯函数，不读时钟、不 import React。
//
// 时长只按 hc 的真实状态算（DESIGN 第 37 条）：`status` 是节点自己的状态（hc 原值，#408 合并后是
// 它的「完成 / 空闲」），不是「下级在工作所以亮起」（`lit`）之后的，所以 Commander 自己空闲时没有时长。

import type { FlowWork } from "../api/types";
import type { Msg, Params } from "../i18n/core";

/** 节点上的工作记录，时间换成了本机的钟（见 `toLocalWork`）。 */
export interface Work {
  /** 这次工作里已结束各段之和（受阻的时间不算）。 */
  workedMs: number;
  /** 正在进行那一段的起点（本机时钟）；不在 working 时为 `null`。 */
  sinceMs: number | null;
}

/** 节点上显示什么：`live` 每秒走，`paused`（受阻）与 `ended`（完成、出错）静止。 */
export interface WorkShown {
  kind: "live" | "paused" | "ended";
  ms: number;
}

/**
 * 把 serve 给的 `work` 换到本机的钟上：`offsetMs` = `generated_ms − 收到回复时本机的 Date.now()`。
 * Windows app 连 WSL 里的 serve 时两边的钟可能差几百毫秒；不换算，刚开始工作的节点会显示负数或跳秒。
 */
export function toLocalWork(work: FlowWork | null | undefined, offsetMs: number): Work | null {
  if (work === null || work === undefined) return null;
  return { workedMs: work.worked_ms, sinceMs: work.since_ms === null ? null : work.since_ms - offsetMs };
}

/**
 * 这个节点此刻显示的时长；`null` = 不显示。`status` 是 hc 的状态词（#408 之后是「完成 / 空闲」判断过的），
 * `work` 与状态对不上（working 却没有进行中的段，或反过来）时不显示：宁可不显示，也不显示错的。
 */
export function workShown(status: string | null, work: Work | null, nowMs: number): WorkShown | null {
  if (work === null) return null;
  if (status === "working") {
    if (work.sinceMs === null) return null;
    return { kind: "live", ms: work.workedMs + Math.max(0, nowMs - work.sinceMs) };
  }
  if (work.sinceMs !== null) return null;
  if (status === "blocked") return { kind: "paused", ms: work.workedMs };
  if (status === "done" || status === "error") return { kind: "ended", ms: work.workedMs };
  return null;
}

const SECOND = 1000;
const MINUTE = 60 * SECOND;
const HOUR = 60 * MINUTE;
const DAY = 24 * HOUR;

const pad = (n: number): string => String(n).padStart(2, "0");

/** 时长的文案（交给 `t()`）：`45s`、`3m 12s`、`1h 05m`、`2d 3h`。往下取整，不四舍五入（走秒时不会跳回去）。 */
export function formatDuration(ms: number): { msg: Msg; params: Params } {
  const total = Math.max(0, Math.floor(ms / SECOND));
  if (ms < MINUTE) return { msg: "{s}s", params: { s: total } };
  if (ms < HOUR) return { msg: "{m}m {s}s", params: { m: Math.floor(total / 60), s: pad(total % 60) } };
  if (ms < DAY) {
    const minutes = Math.floor(total / 60);
    return { msg: "{h}h {m}m", params: { h: Math.floor(minutes / 60), m: pad(minutes % 60) } };
  }
  const hours = Math.floor(total / 3600);
  return { msg: "{d}d {h}h", params: { d: Math.floor(hours / 24), h: hours % 24 } };
}

/**
 * 节点此刻显示的时长（评审 P1-2）：等待中（自己完成 / 空闲、下级在工作）一律不显示，哪怕它自己上一次工作的
 * 时长还没看过（用户 2026-12-09：等待不计时）；其余交给 `workShown`，按过了已读轮次的状态 `shown` 算。
 */
export function nodeWork(
  node: { shown: string | null; work: Work | null; waiting: boolean },
  nowMs: number,
): WorkShown | null {
  return node.waiting ? null : workShown(node.shown, node.work, nowMs);
}
