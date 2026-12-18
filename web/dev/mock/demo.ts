// 演示模式（开发专用）：`?demo=launch` 时把整个页面接到一只**虚拟时钟**上，由 `window.__demo.seek(ms)` 一帧一帧
// 往前推。供 60fps 素材采集（`demo-anim/scripts/capture-live.mjs`）用：同一个毫秒数永远得到同一幅画面，
// 不靠 sleep、不靠录屏，每一帧都是真 app 组件在那一刻的样子。
//
// 时钟：覆盖 `Date.now`、`performance.now`、`setTimeout` / `setInterval` / `requestAnimationFrame`，以及
// `document.timeline.currentTime`（CSS 动画 / 过渡）和页面里 `el.animate()` 出来的 WAAPI 动画（按出生时刻推进）。
// 页面轮询（3 秒一次的 `/api/instances`、`/api/flow/graph`）和 1 秒的时钟都落在虚拟时间上，所以状态切换
// 只发生在 3000 毫秒的整数倍上：0–6 秒 Commander 派活、6–15 秒 be-dev 干活、15–18 秒 Commander 读报告、
// 18–27 秒 reviewer 评审、27–30 秒 Commander 读结论、30–36 秒验收合并、36 秒起全员完成。
//
// 终端：每个员工的 ANSI 记录按时间排好（逐字打出来的 `crew dispatch …`、工具调用、测试输出），`seek` 时
// 只把「到这一刻为止」的字节推进已接上的流（`demoAttachStream`）；晚打开的终端先把前缀一次补上。
// 界面动作（`demoClip` 选一组）：`dispatch` 6.5 秒自动新开 be-dev 的预览标签页；`accept` 35 秒切到纯协作图；
// `tour` 39 秒切改动页、42 秒切员工页；`memory` 45.8 秒点「记忆」页签、逐字填表、53 秒点「添加」。
//
// 只被 `install.ts` 引用；正式构建里没有它（`web/bundle.test.ts` 检查）。没有 `?demo=` 时本模块什么也不做。

import type {
  FlowGraphNode,
  FlowGraphReply,
  FlowWork,
  HcTerminal,
  InstanceParent,
  Instances,
  MemoryApplied,
  MemoryRow,
  StaffDetail,
} from "../../src/api/types.ts";
import type { WireReply, WireRequest } from "../../src/api/wire.ts";
import * as data from "./data.ts";
import { ROOT } from "./scenario.ts";

const knobs = new URLSearchParams(globalThis.location?.search ?? "");
/** 开着演示模式吗（地址栏带 `demo`）。 */
export const DEMO = knobs.has("demo");
const CLIP = knobs.get("demoClip") ?? "full";
/** `mockStaff=none`（或 `demoClip=onboard`）：开局一个员工都没有，点「新建 Commander」之后才出现。 */
const EMPTY_START = knobs.get("mockStaff") === "none" || CLIP === "onboard";
let onboardHired = false;

/** 虚拟时间的起点（挂到 2026-09 的某个时刻，页面上「今天」的日期看起来正常）。 */
const BASE = 1_790_000_000_000;
const WHERE = "acme";
const WORKTREE = `${ROOT}/.crew/worktrees/rate-limiter`;

// ---- 时间线（毫秒） ----

/** 状态关键点（都落在 3000 的整数倍上，跟页面轮询对齐）。 */
export const T = {
  beDevStart: 6_000,
  beDevDone: 15_000,
  reviewStart: 18_000,
  reviewDone: 27_000,
  acceptStart: 30_000,
  merged: 36_000,
  tourChanges: 39_000,
  tourStaff: 42_000,
  memTab: 45_800,
  memTitleStart: 47_000,
  memTitleEnd: 48_500,
  memTextStart: 49_200,
  memTextEnd: 52_400,
  memAdd: 53_000,
} as const;

/** 上手片段（08-onboard）：空状态 → 点「新建 Commander」→ 员工出现 → Commander 终端打开 → 打出第一条请求。 */
const ONBOARD = {
  click: 1_200,
  openTerm: 3_100,
  typeStart: 3_300,
  submit: 4_500,
} as const;
const ONBOARD_TEXT = "Fix the rate limiter: requests are rejected right after the window resets.";

// ---- 虚拟时钟 ----

let vnow = 0;
let installed = false;

interface Timer {
  id: number;
  at: number;
  fn: () => void;
  args: unknown[];
  /** 周期（毫秒）；`null` = 一次性。 */
  repeat: number | null;
  seq: number;
}

let timers: Timer[] = [];
let nextTimerId = 1;
let timerSeq = 0;
interface RafEntry {
  id: number;
  fn: FrameRequestCallback;
}
let rafQueue: RafEntry[] = [];
let nextRafId = 1;
const errors: string[] = [];

const RealDate = Date;
const realSetTimeout = globalThis.setTimeout.bind(globalThis);
const realGetAnimations = document.getAnimations.bind(document);

function reportError(error: unknown): void {
  const text = error instanceof Error ? `${error.name}: ${error.message}` : String(error);
  errors.push(`[${vnow}] ${text}`);
  console.error("crew demo:", error);
}

const animBorn = new WeakMap<Animation, number>();

function driveTimeline(): void {
  // CSS 动画 / 过渡走 document.timeline；把它钉在虚拟时间上（Chrome 允许写）。
  try {
    (document.timeline as { currentTime: number }).currentTime = vnow;
  } catch {
    /* 不能写就退回真实时间轴（动画仍会动，只是不随 seek 定格） */
  }
  // WAAPI（标签页切换的 FLIP 等）：按第一次看见它的时刻起算，暂停后手动给 currentTime。
  for (const a of realGetAnimations()) {
    let born = animBorn.get(a);
    if (born === undefined) {
      born = vnow;
      animBorn.set(a, born);
    }
    try {
      if (a.playState === "running") a.pause();
      if (a.playState !== "idle") a.currentTime = Math.max(0, vnow - born);
    } catch {
      /* 已经结束或已取消 */
    }
  }
}

/** 推进到 `vnow + ms`：按时间顺序把到期的定时器都跑完，再排空 rAF 队列，最后把动画时间轴对齐。 */
function tick(ms: number): void {
  const target = vnow + ms;
  for (;;) {
    let next: Timer | undefined;
    for (const t of timers) {
      if (t.at > target) continue;
      if (next === undefined || t.at < next.at || (t.at === next.at && t.seq < next.seq)) next = t;
    }
    if (next === undefined) break;
    vnow = Math.max(vnow, next.at);
    if (next.repeat === null) timers = timers.filter((t) => t !== next);
    else {
      next.at = vnow + next.repeat;
      next.seq = timerSeq++;
    }
    try {
      (next.fn as (...a: unknown[]) => void)(...next.args);
    } catch (error) {
      reportError(error);
    }
  }
  vnow = target;
  pumpSinks();
  applyTypers();
  let rounds = 0;
  while (rafQueue.length > 0 && rounds < 8) {
    const batch = rafQueue;
    rafQueue = [];
    rounds++;
    for (const entry of batch) {
      try {
        entry.fn(vnow);
      } catch (error) {
        reportError(error);
      }
    }
  }
  driveTimeline();
}

/** 让 React 提交、让 promise 链跑完（真实定时器，不经过虚拟时钟）。 */
function settle(rounds: number): Promise<void> {
  return new Promise((resolve) => {
    const step = (left: number): void => {
      if (left <= 0) {
        resolve();
        return;
      }
      realSetTimeout(() => step(left - 1), 0);
    };
    step(rounds);
  });
}

function nextTimerAt(limit: number): number {
  let min = Infinity;
  for (const t of timers) if (t.at <= limit && t.at < min) min = t.at;
  return min;
}

function installClock(): void {
  if (installed) return;
  installed = true;

  function FakeDate(this: unknown, ...args: unknown[]): string | Date {
    if (new.target === undefined) return new RealDate(BASE + vnow).toString();
    if (args.length === 0) return new RealDate(BASE + vnow);
    const Real = RealDate as unknown as new (...a: unknown[]) => Date;
    return new Real(...args);
  }
  FakeDate.now = () => BASE + vnow;
  FakeDate.parse = RealDate.parse;
  FakeDate.UTC = RealDate.UTC;
  FakeDate.prototype = RealDate.prototype;
  globalThis.Date = FakeDate as unknown as DateConstructor;

  Object.defineProperty(performance, "now", { value: () => vnow, configurable: true, writable: true });

  globalThis.setTimeout = ((handler: TimerHandler, timeout?: number, ...args: unknown[]) => {
    if (typeof handler !== "function") return 0;
    const id = nextTimerId++;
    const delay = Math.max(0, Number(timeout ?? 0) || 0);
    timers.push({ id, at: vnow + delay, fn: handler as () => void, args, repeat: null, seq: timerSeq++ });
    return id;
  }) as unknown as typeof setTimeout;

  globalThis.setInterval = ((handler: TimerHandler, timeout?: number, ...args: unknown[]) => {
    if (typeof handler !== "function") return 0;
    const id = nextTimerId++;
    const delay = Math.max(1, Number(timeout ?? 0) || 0);
    timers.push({ id, at: vnow + delay, fn: handler as () => void, args, repeat: delay, seq: timerSeq++ });
    return id;
  }) as unknown as typeof setInterval;

  globalThis.clearTimeout = ((id?: number) => {
    if (id !== undefined) timers = timers.filter((t) => t.id !== id);
  }) as typeof clearTimeout;
  globalThis.clearInterval = globalThis.clearTimeout;

  globalThis.requestAnimationFrame = ((fn: FrameRequestCallback) => {
    const id = nextRafId++;
    rafQueue.push({ id, fn });
    return id;
  }) as typeof requestAnimationFrame;
  globalThis.cancelAnimationFrame = ((id: number) => {
    rafQueue = rafQueue.filter((entry) => entry.id !== id);
  }) as typeof cancelAnimationFrame;
}

// ---- ANSI 终端记录 ----

const B = "\x1b[1m";
const D = "\x1b[2m";
const R = "\x1b[0m";
const ORANGE = "\x1b[38;2;215;119;87m";
const GREEN = "\x1b[32m";
const BLUE = "\x1b[34m";
const YELLOW = "\x1b[33m";
const GRAY = "\x1b[90m";
const CYAN = "\x1b[36m";
const b = (s: string) => `${B}${s}${R}`;
const d = (s: string) => `${D}${s}${R}`;
const c = (color: string, s: string) => `${color}${s}${R}`;

interface Unit {
  at: number;
  text: string;
  plain: boolean;
  /** spinner 状态行（原地重画的那一行），纯文本 /screen 里不重复算。 */
  spin?: boolean;
}

/** 一个终端脚本：`.at(t)` 跳到时刻，`.line(…)` 立刻输出一行，`.type(…)` 逐字打出，`.wait(ms)` 等一会。 */
class Script {
  t = 0;
  units: Unit[] = [];

  at(ms: number): this {
    this.t = Math.max(this.t, ms);
    return this;
  }

  wait(ms: number): this {
    this.t += ms;
    return this;
  }

  /** 一行（带换行），整行在同一时刻出现。 */
  line(text: string): this {
    this.units.push({ at: this.t, text: text + "\r\n", plain: false });
    return this;
  }

  /** 空行（整行留白）。 */
  blank(): this {
    return this.line("");
  }

  /** 逐字输出（像人在终端里打字）；`perChar` 每个字符的间隔。 */
  type(text: string, perChar = 16): this {
    for (const ch of text) {
      this.units.push({ at: this.t, text: ch, plain: false });
      this.t += perChar;
    }
    return this;
  }

  /** 逐字输出后回车。 */
  submit(text: string, perChar = 16): this {
    this.type(text, perChar);
    this.units.push({ at: this.t, text: "\r\n", plain: false });
    return this;
  }
}

function stripAnsi(text: string): string {
  return text.replace(/\x1b\[[0-9;?]*[ -/]*[@-~]/gu, "");
}

const SCRIPTS = new Map<string, Unit[]>();
const PLAIN = new Map<string, string>();

/** 「正在干活」的状态行：给定时刻返回这一行要显示的文字，不在工作时段返回 null。 */
type Active = (t: number) => string | null;

const SPIN_EVERY = 80;

/**
 * 在行与行之间的停顿里补上原地刷新的 spinner 状态行（`\r\x1b[2K` + 新文字），结束前清掉那一行。
 * 这样终端在「思考 / 跑测试」的停顿里也有连续的 spinner 和计时，不会一动不动。
 */
function fillSpinner(units: Unit[], active: Active): Unit[] {
  const sorted = [...units].sort((a, b) => a.at - b.at);
  const out: Unit[] = [];
  let lineStart = true;
  for (const u of sorted) {
    const prev = out[out.length - 1];
    if (prev && lineStart) {
      const a = prev.at + 1;
      const b = u.at - 1;
      if (b - a >= 2 * SPIN_EVERY && active(a) !== null) {
        for (let t = a + 20; t < b; t += SPIN_EVERY) {
          const text = active(t);
          if (text !== null) out.push({ at: t, text: "\r\x1b[2K" + text, plain: false, spin: true });
        }
        out.push({ at: b, text: "\r\x1b[2K", plain: false, spin: true });
      }
    }
    out.push(u);
    lineStart = u.text.endsWith("\r\n") || u.text === "\r\x1b[2K";
  }
  return out;
}

function register(address: string, script: Script, active?: Active): void {
  const units = active ? fillSpinner(script.units, active) : script.units;
  SCRIPTS.set(address, units);
  PLAIN.set(address, units.filter((u) => u.spin !== true).map((u) => stripAnsi(u.text)).join(""));
}

const PI_FRAMES = "⠋⠙⠹⠸⠼⠴⠦⠧⠇⠏";
const CLAUDE_FRAMES = ["✻", "✳", "✶", "✢", "✳", "✶"];
const CODEX_FRAMES = ["◐", "◓", "◑", "◒"];

/** Commander（pi）：工作时段里的状态行。 */
const piActive: Active = (t) => {
  const working = t < 6_000 ? t >= 4_870 : (t >= 15_100 && t < 18_000) || (t >= 27_100 && t < 30_000) || (t >= 30_200 && t < 36_000);
  if (!working) return null;
  const g = PI_FRAMES[Math.floor(t / SPIN_EVERY) % PI_FRAMES.length] ?? "⠋";
  return `  ${c(ORANGE, g)} ${c(CYAN, "Working…")} ${d(`(${Math.floor(t / 1000)}s · esc to interrupt)`)}`;
};

/** be-dev（Claude Code）：6.8 秒起干活到 15 秒。 */
const claudeActive: Active = (t) => {
  if (t < 6_800 || t >= 15_000) return null;
  const g = CLAUDE_FRAMES[Math.floor(t / SPIN_EVERY) % CLAUDE_FRAMES.length] ?? "✻";
  const secs = Math.floor((t - 6_000) / 1000) + 12;
  return `  ${ORANGE}${g}${R} ${ORANGE}Claulding…${R} ${d(`(${secs}s · ↓ 2.4k tokens · thinking with medium effort)`)}`;
};

/** reviewer（Codex）：18.9 秒（提示词打完）起干活到 27 秒。 */
const codexActive: Active = (t) => {
  if (t < 18_900 || t >= 27_000) return null;
  const g = CODEX_FRAMES[Math.floor(t / SPIN_EVERY) % CODEX_FRAMES.length] ?? "◐";
  const secs = Math.floor((t - 18_000) / 1000);
  return `  ${c(CYAN, g)} ${c(CYAN, "Thinking…")} ${d(`(${secs}s · esc to interrupt)`)}`;
};

/** 上手片段里的 Commander：4.5 秒提交请求后开始干活。 */
const onboardActive: Active = (t) => {
  if (t < ONBOARD.submit + 200) return null;
  const g = PI_FRAMES[Math.floor(t / SPIN_EVERY) % PI_FRAMES.length] ?? "⠋";
  return `  ${c(ORANGE, g)} ${c(CYAN, "Working…")} ${d(`(${Math.floor((t - ONBOARD.submit) / 1000)}s · esc to interrupt)`)}`;
};

function buildScripts(): void {
  // ---- m1 Commander（pi）----
  if (EMPTY_START) {
    const s = new Script();
    s.at(0).line(`  ${b("pi")} ${d("v0.52.9 · commander · ~/acme")}`);
    s.line(`  ${d("────────────────────────────────────────────────")}`);
    s.blank();
    s.at(300).line(`  ${d("●")} Commander ready ${d("· waiting for your first request")}`);
    s.blank();
    s.at(600).type("  ", 16).type("› ", 16);
    s.at(ONBOARD.typeStart).type(ONBOARD_TEXT, 16);
    s.at(ONBOARD.submit).line("");
    s.at(ONBOARD.submit).line(`  ${d("●")} ${c(CYAN, "Thinking")} ${d("…")}`);
    s.at(ONBOARD.submit + 300).line(`  ${d("●")} ${c(CYAN, "Splitting the task")}  ${d("2 staff · 1 worktree")}`);
    s.at(ONBOARD.submit + 600).line(`  ${d("●")} ${c(GREEN, "Read")}  ${d("src/acme_api/rate_limit.py")} ${d("· 84 lines")}`);
    s.at(ONBOARD.submit + 900).line(`  ${d("●")} ${c(GREEN, "Read")}  ${d("tests/test_rate_limit.py")} ${d("· 61 lines")}`);
    s.at(ONBOARD.submit + 1200).line(`  ${d("●")} ${c(CYAN, "Brief")}  ${d("be-dev · Backend developer (Claude Code)")}`);
    s.at(ONBOARD.submit + 2400).type("  ", 16).type("› ", 16);
    register("m1", s, onboardActive);
  } else {
    const s = new Script();
    s.at(0).line(`  ${b("pi")} ${d("v0.52.9 · commander · ~/acme")}`);
    s.line(`  ${d("────────────────────────────────────────────────")}`);
    s.blank();
    s.at(400).line(`  ${b("You")}  Fix the rate limiter: requests are rejected`);
    s.line(`       right after the window resets.`);
    s.blank();
    s.at(900).line(`  ${d("●")} ${c(CYAN, "Thinking")} ${d("…")}`);
    s.at(1200).line(`  ${d("●")} ${c(CYAN, "Splitting the task")}  ${d("2 staff · 1 worktree")}`);
    s.at(1500).line(`  ${d("●")} ${c(GREEN, "Read")}  ${d("src/acme_api/rate_limit.py")} ${d("· 84 lines")}`);
    s.at(1800).line(`  ${d("●")} ${c(GREEN, "Read")}  ${d("tests/test_rate_limit.py")} ${d("· 61 lines")}`);
    s.at(2100).line(`  ${d("●")} ${c(CYAN, "Brief")}  ${d("be-dev · Backend developer (Claude Code)")}`);
    s.at(2400).line(`  ${d("●")} ${c(CYAN, "Brief")}  ${d("reviewer · Code reviewer (Codex)")}`);
    s.blank();
    s.at(2600).line(`  ${d("›")} ${b("crew brief")} rate-limiter  ${d("--staff")} be-dev,reviewer`);
    s.at(2800).line(`  ${d("✓")} brief written  ${d("~/.crew/tasks/rate-limiter.md")}`);
    s.at(3000).line(`  ${d("›")} ${b("git worktree add")} -b fix/rate-limiter .crew/worktrees/rate-limiter main`);
    s.at(3300).line(`  ${d("Preparing worktree")} ${d("(new branch 'fix/rate-limiter')")}`);
    s.at(3600).line(`  ${d("HEAD is now at 4c1e9a2")} ${d("rate_limit: sliding window counter")}`);
    s.blank();
    s.at(3800).line(`  ${d("›")} ${b("crew dispatch")} be-dev ${d("--cwd")} .crew/worktrees/rate-limiter ${d("--task")} ~/.crew/tasks/rate-limiter.md`);
    s.at(4100).line(`  ${d("●")} be-dev ${c(BLUE, "working")}  ${d("m2 · Claude Code · claude-opus-5-5")}`);
    s.at(4300).line(`  ${d("›")} ${b("crew dispatch")} reviewer ${d("--task")} ~/.crew/tasks/rate-limiter.md ${d("--wait")}`);
    s.at(4600).line(`  ${d("●")} reviewer ${c(GRAY, "standing by")}  ${d("m3 · Codex")}`);
    s.blank();
    s.at(4800).type("  ", 16).type("› ", 16);
    // 15 秒：be-dev 回报
    s.at(15_100).line("");
    s.at(15_100).line(`  ${d("●")} ${c(GREEN, "hc from m2")}  ${b("report ready")}  ${d("~/.crew/reports/rate-limiter.md")} ${d("· verdict: PASS")}`);
    s.at(15_400).line(`  ${d("●")} ${c(CYAN, "Read")}  ${d("~/.crew/reports/rate-limiter.md")} ${d("· 38 lines")}`);
    s.at(15_700).line(`  ${d("●")} ${c(CYAN, "Thinking")}  ${d("fix touches 2 files · 41 insertions, 7 deletions")}`);
    s.at(16_000).line(`  ${d("●")} ${c(GREEN, "Checks")}  ${d("worktree clean · branch fix/rate-limiter · 1 commit ahead")}`);
    s.at(16_300).line(`  ${d("●")} ${c(CYAN, "Brief")}  ${d("hand to reviewer for code review")}`);
    s.blank();
    s.at(16_500).type("  › ", 16).submit("hc send m3 \"Review fix/rate-limiter. Report to commander.\"", 16);
    s.at(17_200).line(`  ${d("✓")} sent to reviewer ${d("(m3)")}`);
    s.at(17_600).type("  ", 16).type("› ", 16);
    // 27 秒：reviewer 结论
    s.at(27_100).line("");
    s.at(27_100).line(`  ${d("●")} ${c(GREEN, "hc from m3")}  ${b("review complete")}  ${d("~/.crew/reports/rate-limiter-review.md")} ${d("· verdict: PASS")}`);
    s.at(27_400).line(`  ${d("●")} ${c(CYAN, "Read")}  ${d("verdict: PASS — no issues found")}`);
    s.at(27_700).line(`  ${d("●")} ${c(GREEN, "Checks")}  ${d("48 tests pass · diff reviewed · worktree clean")}`);
    s.at(28_000).line(`  ${d("●")} ${c(CYAN, "Thinking")}  ${d("accept be-dev's fix and merge")}`);
    s.blank();
    s.at(28_300).type("  › ", 16).submit("crew accept m2 m3", 16);
    s.at(29_000).line(`  ${d("●")} be-dev ${c(GREEN, "accepted")}  ${d("report · PASS")}`);
    s.at(29_200).line(`  ${d("●")} reviewer ${c(GREEN, "accepted")}  ${d("verdict · PASS")}`);
    s.at(29_400).line(`  ${d("●")} Commander ${c(BLUE, "working")}  ${d("Accepting be-dev's fix")}`);
    // 30–36 秒：合并
    s.at(30_200).line("");
    s.at(30_200).line(`  ${d("●")} ${c(CYAN, "Thinking")}  ${d("reviewer: no issues found")}`);
    s.at(30_600).line(`  ${d("●")} ${c(GREEN, "Checks")}  ${d("48 passed")} ${d("· pytest -q")}`);
    s.at(31_200).line(`  ${d("●")} ${c(CYAN, "Merge")}  ${d("fix/rate-limiter")} ${d("→")} main`);
    s.at(31_500).type("  › ", 16).submit("git merge --no-ff fix/rate-limiter -m \"Merge fix/rate-limiter: reset clears the bucket\"", 12);
    s.at(33_000).line(`  ${d("Merge made by the 'ort' strategy.")}`);
    s.at(33_200).line(`   src/acme_api/rate_limit.py | 18 ${c(GREEN, "++++++++")}${c(YELLOW, "---")}`);
    s.at(33_400).line(`   tests/test_rate_limit.py   | 26 ${c(GREEN, "+++++++++++++++++++++")}${c(YELLOW, "-")}`);
    s.at(33_600).line(`   2 files changed, 41 insertions(+), 7 deletions(-)`);
    s.at(33_900).line(`  ${d("›")} ${b("git worktree remove")} .crew/worktrees/rate-limiter`);
    s.at(34_300).line(`  ${d("●")} ${c(GREEN, "Checks")}  ${d("pytest -q · 48 passed in 2.19s")}`);
    s.at(34_600).line(`  ${d("●")} ${c(GREEN, "Checks")}  ${d("main clean · fix/rate-limiter merged · worktree removed")}`);
    s.at(35_000).line(`  ${d("●")} ${c(CYAN, "Thinking")}  ${d("summarise and report to you")}`);
    s.blank();
    s.at(35_400).line(`  ${b("Done.")} The rate limiter fix is on main, reviewed by reviewer,`);
    s.at(35_600).line(`  and all 48 tests pass.`);
    s.at(35_900).type("  ", 16).type("› ", 16);
    register("m1", s, piActive);
  }

  // ---- m2 be-dev（Claude Code）----
  {
    const s = new Script();
    s.at(0).line(`  ${b("✻")} ${ORANGE}Welcome to Claude Code${R}`);
    s.blank();
    s.at(200).line(`  ${d("/help for help, /status for your current setup")}`);
    s.blank();
    s.at(400).line(`  ${d("cwd:")} ~/acme/.crew/worktrees/rate-limiter`);
    s.at(500).line(`  ${d("branch:")} fix/rate-limiter`);
    s.blank();
    s.at(6_200).line(`  ${b(">")} Fix the rate limiter bug described in ~/.crew/tasks/rate-limiter.md`);
    s.at(6_500).line(`    ${d("· Task · rate-limiter")}`);
    s.at(6_800).line(`    ${d("Read the task and the failing test, fix src/acme_api/rate_limit.py, run the tests.")}`);
    s.blank();
    s.at(7_100).line(`  ${ORANGE}●${R} ${b("Read")}(${d("src/acme_api/rate_limit.py")})`);
    s.at(7_400).line(`    ${d("⎿")}  Read 84 lines`);
    s.at(7_800).line(`  ${ORANGE}●${R} ${b("Read")}(${d("tests/test_rate_limit.py")})`);
    s.at(8_100).line(`    ${d("⎿")}  Read 61 lines`);
    s.blank();
    s.at(8_400).line(`  ${ORANGE}●${R} ${b("Update")}(${d("src/acme_api/rate_limit.py")})`);
    s.at(8_700).line(`    ${d("⎿")}  Updated with ${c(GREEN, "12 additions")} and ${c(YELLOW, "6 removals")}`);
    s.at(9_000).line(`      ${d("def reset(self, now):")}`);
    s.at(9_100).line(`      ${d("-    self.count = 0")}`);
    s.at(9_200).line(`      ${c(GREEN, "+    self.count = 0")}`);
    s.at(9_300).line(`      ${c(GREEN, "+    self.window_start = now")}`);
    s.blank();
    s.at(9_500).line(`  ${ORANGE}●${R} ${b("Bash")}(${d("pytest -q tests/test_rate_limit.py")})`);
    s.at(10_100).line(`    ${d("⎿")}  ${c(YELLOW, "1 failed")}, 7 passed in 0.41s`);
    s.at(10_300).line(`      ${c(YELLOW, "FAILED")} tests/test_rate_limit.py::test_window_reset_clears_counter`);
    s.at(10_500).line(`      ${d("AssertionError: assert 3 == 1")}`);
    s.blank();
    s.at(11_100).line(`    ${d("The reset path zeroes the counter but keeps the old window_start,")}`);
    s.at(11_300).line(`    ${d("so the next request lands in the expired window.")}`);
    s.at(11_600).line(`    ${d("Fix: clear both in reset(), and add a regression test with a fake clock.")}`);
    s.blank();
    s.at(12_000).line(`  ${ORANGE}●${R} ${b("Update")}(${d("tests/test_rate_limit.py")})`);
    s.at(12_300).line(`    ${d("⎿")}  Updated with ${c(GREEN, "29 additions")} and ${c(YELLOW, "1 removal")}`);
    s.at(12_500).line(`  ${ORANGE}●${R} ${b("Bash")}(${d("pytest -q")})`);
    s.at(12_900).line(`    ${d("⎿")}  ${c(GREEN, "48 passed")} in 2.31s`);
    s.at(13_100).line(`  ${ORANGE}●${R} ${b("crew_mem_add")}(${d("Rate limiter tests use a fake clock")})`);
    s.at(13_300).line(`    ${d("⎿")}  ${c(GREEN, "✓")} saved to be-dev's project memory`);
    s.blank();
    s.at(13_500).line(`  ${b("Fixed.")} Window reset reused the old counter; reset() now clears`);
    s.at(13_700).line(`  both count and window_start, and the regression test fails without the fix.`);
    s.at(13_900).line(`  Report: ${d("~/.crew/reports/rate-limiter.md")} · ${c(GREEN, "PASS")}`);
    s.at(14_100).line(`  ${d("●")} Reported to commander (m1).`);
    s.at(14_300).line(`    ${d("bypass permissions on · esc to interrupt")}`);
    s.blank();
    s.at(14_800).type("  ", 16).type("> ", 16);
    register("m2", s, claudeActive);
  }

  // ---- m3 reviewer（Codex）----
  {
    const s = new Script();
    s.at(0).line(`  ${b("OpenAI Codex")} ${d("· ~/acme · gpt-5.3-codex")}`);
    s.blank();
    s.at(200).line(`  ${d("Ask Codex to do anything")}`);
    s.blank();
    s.at(18_100).type("  ", 16).submit("› Review fix/rate-limiter. Report to commander.", 16);
    s.at(18_800).line(`  ${d("•")} Explored  ${d("Read ~/.crew/reports/rate-limiter.md")}`);
    s.at(19_000).line(`    ${d("Read src/acme_api/rate_limit.py, tests/test_rate_limit.py")}`);
    s.at(19_400).line(`  ${d("•")} Ran  ${b("git diff main..fix/rate-limiter")}`);
    s.at(19_700).line(`    ${d("⎿")} 2 files changed, 41 insertions(+), 7 deletions(-)`);
    s.at(20_000).line(`  ${d("•")} Ran  ${b("pytest -q")}`);
    s.at(20_600).line(`    ${d("⎿")} ${c(GREEN, "48 passed")} in 2.28s`);
    s.at(21_000).line(`  ${d("•")} ${c(CYAN, "Thinking…")} ${d("(reviewing the diff)")}`);
    s.at(22_000).line(`    ${d("Check the reset path: does the next window start from the reset time?")}`);
    s.at(22_500).line(`    ${d("Check the regression test: does it fail without the fix?")}`);
    s.at(23_000).line(`    ${d("Check the public API: no signature changes.")}`);
    s.at(24_000).line(`  ${d("•")} Reviewed  ${d("Window reset clears the bucket; the regression test fails")}`);
    s.at(24_300).line(`    ${d("without the fix. No issues found.")}`);
    s.at(24_700).line(`  ${d("•")} Report written to ${d("~/.crew/reports/rate-limiter-review.md")}`);
    s.at(25_000).line(`    ${d("verdict: PASS · sent to commander (m1)")}`);
    s.blank();
    s.at(26_000).type("  ", 16).type("› ", 16);
    register("m3", s, codexActive);
  }

  // ---- m4 qa（pi，空闲）----
  {
    const s = new Script();
    s.at(0).line(`  ${b("pi")} ${d("v0.52.9 · qa · ~/acme")}`);
    s.line(`  ${d("────────────────────────────────────────────────")}`);
    s.blank();
    s.at(400).line(`  ${d("●")} Smoke tests green on main ${d("(2 minutes ago)")}`);
    s.blank();
    s.at(800).type("  ", 16).type("› ", 16);
    register("m4", s);
  }
}

// ---- 状态时间线 ----

interface DemoDef {
  address: string;
  name: string;
  agent: string;
  staff: string;
  title: string;
  cwd: string;
  parent: string | null;
  raw: string;
  doing: string | null;
  turn: number;
  seen: number;
  workedMs: number;
  /** 这一段工作从虚拟时间的哪一刻起算；不工作时为 `null`。 */
  since: number | null;
}

function stateAt(t: number): DemoDef[] {
  if (EMPTY_START) {
    if (!onboardHired) return [];
    const working = t >= ONBOARD.submit;
    return [
      {
        address: "m1",
        name: "commander",
        agent: "pi",
        staff: "commander",
        title: "Commander",
        cwd: ROOT,
        parent: null,
        raw: working ? "working" : "idle",
        doing: working ? "Splitting the rate limiter fix into tasks" : "Waiting for your first request",
        turn: working ? 2 : 1,
        seen: 1,
        workedMs: 0,
        since: working ? ONBOARD.submit : null,
      },
    ];
  }
  const commander: DemoDef = {
    address: "m1",
    name: "commander",
    agent: "pi",
    staff: "commander",
    title: "Commander",
    cwd: ROOT,
    parent: null,
    raw: "idle",
    doing: "Waiting on be-dev's rate limiter fix",
    turn: 12,
    seen: 12,
    workedMs: 618_000,
    since: null,
  };
  if (t < T.beDevStart) {
    Object.assign(commander, { raw: "working", doing: "Splitting the rate limiter fix into tasks", turn: 12, seen: 11, workedMs: 612_000, since: 0 });
  } else if (t < T.beDevDone) {
    Object.assign(commander, { raw: "idle", doing: "Waiting on be-dev's rate limiter fix", turn: 12, seen: 12, workedMs: 618_000, since: null });
  } else if (t < T.reviewStart) {
    Object.assign(commander, { raw: "working", doing: "Reading be-dev's report", turn: 13, seen: 12, workedMs: 618_000, since: T.beDevDone });
  } else if (t < T.reviewDone) {
    Object.assign(commander, { raw: "idle", doing: "Waiting on reviewer's verdict", turn: 13, seen: 13, workedMs: 621_000, since: null });
  } else if (t < T.acceptStart) {
    Object.assign(commander, { raw: "working", doing: "Reading reviewer's verdict", turn: 14, seen: 13, workedMs: 621_000, since: T.reviewDone });
  } else if (t < T.merged) {
    Object.assign(commander, { raw: "working", doing: "Accepting be-dev's fix", turn: 14, seen: 13, workedMs: 624_000, since: T.acceptStart });
  } else {
    Object.assign(commander, { raw: "idle", doing: "Accepted: rate limiter fix merged", turn: 15, seen: 14, workedMs: 630_000, since: null });
  }

  const beDev: DemoDef = {
    address: "m2",
    name: "be-dev",
    agent: "claude",
    staff: "be-dev",
    title: "Backend developer",
    cwd: WORKTREE,
    parent: "m1",
    raw: "idle",
    doing: "Standing by",
    turn: 1,
    seen: 1,
    workedMs: 68_000,
    since: null,
  };
  if (t >= T.beDevStart && t < T.beDevDone) {
    Object.assign(beDev, { raw: "working", doing: "Fixing the rate limiter bug", turn: 2, seen: 1, workedMs: 68_000, since: T.beDevStart });
  } else if (t >= T.beDevDone) {
    Object.assign(beDev, { raw: "idle", doing: "Reported: fix ready, tests pass", turn: 3, seen: 2, workedMs: 77_000, since: null });
  }

  const reviewer: DemoDef = {
    address: "m3",
    name: "reviewer",
    agent: "codex",
    staff: "reviewer",
    title: "Code reviewer",
    cwd: ROOT,
    parent: "m1",
    raw: "idle",
    doing: "Standing by for review",
    turn: 1,
    seen: 1,
    workedMs: 156_000,
    since: null,
  };
  if (t >= T.reviewStart && t < T.reviewDone) {
    Object.assign(reviewer, { raw: "working", doing: "Reviewing fix/rate-limiter", turn: 2, seen: 1, workedMs: 156_000, since: T.reviewStart });
  } else if (t >= T.reviewDone) {
    Object.assign(reviewer, { raw: "idle", doing: "Reviewed: PASS, no issues", turn: 3, seen: 2, workedMs: 165_000, since: null });
  }

  const qa: DemoDef = {
    address: "m4",
    name: "qa",
    agent: "pi",
    staff: "qa",
    title: "QA engineer",
    cwd: ROOT,
    parent: "m1",
    raw: "idle",
    doing: "Smoke tests green on main",
    turn: 1,
    seen: 1,
    workedMs: 92_000,
    since: null,
  };
  return [commander, beDev, reviewer, qa];
}

const reportTo = (d: DemoDef) => (d.parent === null ? null : { name: "commander", address: "m1", source: "label" as const });

function demoInstances(): Instances {
  const defs = stateAt(vnow);
  const shells: Instances["shells"] = [
    { address: "s1", name: "shell-1", agent: null, status: null, state: "live", where: WHERE, cwd: "/home/dev", parent: null },
  ];
  if (defs.length === 0) return { terminals: [], tree: [], shells };
  const terminals: HcTerminal[] = defs.map((d) => ({
    address: d.address,
    name: d.name,
    staff: d.staff,
    alias: null,
    agent: d.agent,
    status: d.raw,
    state: "live",
    turn: d.turn,
    seen_turn: d.seen,
    where: WHERE,
    cwd: d.cwd,
    parent: d.parent,
    doing: d.doing,
    reports_to: reportTo(d),
    liaisons: [],
  }));
  const root = defs[0] as DemoDef;
  const parent: InstanceParent = {
    address: root.address,
    name: root.name,
    staff: root.staff,
    alias: null,
    agent: root.agent,
    status: root.raw,
    state: "live",
    turn: root.turn,
    seen_turn: root.seen,
    where: WHERE,
    present: true,
    doing: root.doing,
    reports_to: null,
    liaisons: [],
  };
  return {
    terminals,
    tree: [{ parent, children: defs.slice(1).map((d) => ({ address: d.address, children: [] })) }],
    shells,
  };
}

function workOf(d: DemoDef): FlowWork | null {
  return { worked_ms: d.workedMs, since_ms: d.since === null ? null : BASE + d.since };
}

function demoFlow(now: number): FlowGraphReply {
  const nodes: FlowGraphNode[] = stateAt(vnow).map((d) => ({
    address: d.address,
    kind: d.parent === null ? "root" : "staff",
    parent: d.parent,
    present: true,
    cycle: false,
    name: d.name,
    alias: null,
    where: WHERE,
    agent: d.agent,
    state: "live",
    status: d.raw,
    turn: d.turn,
    seen_turn: d.seen,
    staff: d.staff,
    title: d.title,
    model: d.agent === "claude" ? "claude-opus-5-5" : null,
    doing: d.doing,
    reports_to: d.parent,
    report_source: d.parent === null ? null : "label",
    work: workOf(d),
  }));
  return { generated_ms: now, nodes, others: [] };
}

// ---- 终端流 ----

interface Sink {
  address: string;
  send: (text: string) => void;
  cursor: number;
}

const sinks = new Map<number, Sink>();

function unitsOf(address: string): Unit[] {
  return SCRIPTS.get(address) ?? [];
}

/** 终端流接上：把「到这一刻为止」的记录前缀一次送过去，之后的由 `tick` 逐段推。 */
export function demoAttachStream(id: number, address: string, send: (text: string) => void): void {
  if (!DEMO) return;
  const units = unitsOf(address);
  const sink: Sink = { address, send, cursor: 0 };
  sinks.set(id, sink);
  let text = "";
  while (sink.cursor < units.length && (units[sink.cursor] as Unit).at <= vnow) text += (units[sink.cursor++] as Unit).text;
  if (text !== "") send(text);
}

export function demoDetachStream(id: number): void {
  sinks.delete(id);
}

function pumpSinks(): void {
  for (const sink of sinks.values()) {
    const units = unitsOf(sink.address);
    let text = "";
    while (sink.cursor < units.length && (units[sink.cursor] as Unit).at <= vnow) text += (units[sink.cursor++] as Unit).text;
    if (text !== "") sink.send(text);
  }
}

/** 终端 `GET /api/terminals/:id/screen` 的纯文本（已经打出来的部分）。 */
function demoScreen(address: string): string {
  let plain = "";
  for (const unit of unitsOf(address)) if (unit.at <= vnow) plain += stripAnsi(unit.text);
  return plain;
}

// ---- 后端（/api/instances、/api/flow/graph、/api/staff*） ----

const demoStaff: StaffDetail[] = structuredClone(data.staff);
const demoMemory: Record<string, MemoryRow[]> = structuredClone(data.memory);
const demoProfiles: Record<string, string> = { ...data.profiles };
let demoVersion = 1;

function json(status: number, value: unknown, etag: string | null = null): WireReply {
  return { status, etag, contentType: "application/json", body: JSON.stringify(value) };
}

function parse(body: string | undefined): Record<string, unknown> {
  try {
    return body === undefined ? {} : (JSON.parse(body) as Record<string, unknown>);
  } catch {
    return {};
  }
}

const ADDED_ID = "d4c1";

/** 上手片段里「新建 Commander」建出来的员工（和真实 app 的 commanderHireBody 一致：pi · 全局 · 头衔 Commander）。 */
function onboardDetail(): StaffDetail {
  return {
    name: "commander",
    title: "Commander",
    agent: "pi",
    model: null,
    effort: null,
    scope: "global",
    projects: [],
    skills: [],
    mcp: [],
    args: [],
    memory_entries: 0,
    memory_chars: 0,
  };
}
const onboardSummary = () => {
  const s = onboardDetail();
  return { name: s.name, title: s.title, agent: s.agent, scope: s.scope, memory_entries: s.memory_entries };
};

/** 演示模式接管的 `/api/*`；返回 `null` 表示交给原来的 mock 后端。 */
export function demoHandle(request: WireRequest): WireReply | null {
  if (!DEMO) return null;
  const [path = "", query = ""] = request.path.split("?");
  const method = request.method;
  const body = parse(request.body);
  const now = BASE + vnow;

  if (method === "GET" && path === "/api/instances") return json(200, demoInstances());
  if (method === "GET" && path === "/api/flow/graph") return json(200, demoFlow(now));
  if (method === "GET" && path === "/api/staff") {
    if (EMPTY_START) return json(200, onboardHired ? [onboardSummary()] : []);
    return json(200, demoStaff.map((s) => ({ name: s.name, title: s.title, agent: s.agent, scope: s.scope, memory_entries: s.memory_entries })));
  }
  if (method === "POST" && path === "/api/staff" && EMPTY_START) {
    const name = String(body.name ?? "").trim();
    if (name !== "commander") return json(400, { error: "name is required", hint: "the empty state only creates commander" });
    if (onboardHired) return json(409, { error: `staff ${name} already exists`, hint: "pick another name" });
    onboardHired = true;
    return json(200, { ...onboardSummary(), files: [], template: typeof body.template === "string" ? body.template : "commander" });
  }

  const staffMatch = /^\/api\/staff\/([^/]+)(\/.*)?$/u.exec(path);
  if (staffMatch !== null) {
    const name = decodeURIComponent(staffMatch[1] as string);
    const rest = staffMatch[2] ?? "";
    const who = EMPTY_START ? (onboardHired ? onboardDetail() : undefined) : demoStaff.find((s) => s.name === name);
    if (rest === "/memory" && method === "GET") return json(200, EMPTY_START ? [] : (demoMemory[name] ?? []));
    if (rest === "/memory" && method === "POST") {
      const rows = (demoMemory[name] ??= []);
      const title = typeof body.title === "string" ? body.title : null;
      const text = typeof body.text === "string" ? body.text : "";
      const entry: MemoryRow = {
        id: ADDED_ID,
        title,
        text,
        project: null,
        source: null,
        created: new Date(now).toISOString().slice(0, 10),
        until: null,
        pinned: false,
        injected: true,
      };
      rows.push(entry);
      if (who !== undefined) {
        who.memory_entries = rows.length;
        who.memory_chars += (title?.length ?? 0) + text.length;
      }
      demoVersion += 1;
      const applied: MemoryApplied = {
        op: `add ${ADDED_ID}`,
        action: "add",
        id: ADDED_ID,
        entry: { ...entry },
      };
      return json(200, applied);
    }
    if (rest === "/memory/log" && method === "GET") return json(200, []);
    if (rest === "" && method === "GET") {
      if (who === undefined) return json(404, { error: "not_found", hint: `no staff ${name}` });
      return json(200, who, `"v${demoVersion}"`);
    }
    if (rest === "" && method === "PUT") return json(200, who ?? demoStaff[0], `"v${demoVersion}"`);
  }

  const docsMatch = /^\/docs\/profile\/([^/]+)$/u.exec(path);
  if (docsMatch !== null) {
    const name = decodeURIComponent(docsMatch[1] as string);
    if (method === "GET") {
      const text = EMPTY_START && !onboardHired ? "" : (demoProfiles[name] ?? "");
      return json(200, { text, warnings: [] });
    }
    if (method === "PUT") {
      demoProfiles[name] = typeof body.text === "string" ? body.text : "";
      demoVersion += 1;
      return json(200, { saved: true, warnings: [] });
    }
  }

  const seenMatch = /^\/api\/terminals\/([^/]+)\/seen$/u.exec(path);
  if (method === "POST" && seenMatch !== null) {
    const address = decodeURIComponent(seenMatch[1] as string);
    const turn = typeof body.turn === "number" ? body.turn : 0;
    return json(200, { address, seen_turn: turn, written: false });
  }

  const screenMatch = /^\/api\/terminals\/([^/]+)\/screen$/u.exec(path);
  if (method === "GET" && screenMatch !== null) {
    const address = decodeURIComponent(screenMatch[1] as string);
    return json(200, { complete: true, how: "mock", text: demoScreen(address) });
  }

  void query;
  return null;
}

// ---- 界面动作 ----

interface Action {
  at: number;
  run: () => void | Promise<void>;
}

const actions: Action[] = [];
let actionIndex = 0;

function action(at: number, run: () => void | Promise<void>): void {
  actions.push({ at, run });
}

function gotoHash(hash: string): void {
  if (location.hash === hash) return;
  history.replaceState(null, "", hash);
  window.dispatchEvent(new HashChangeEvent("hashchange"));
}

function synthClick(el: Element): void {
  const opts = { bubbles: true, cancelable: true, view: window, button: 0 };
  el.dispatchEvent(new PointerEvent("pointerdown", opts));
  el.dispatchEvent(new MouseEvent("mousedown", opts));
  el.dispatchEvent(new PointerEvent("pointerup", opts));
  el.dispatchEvent(new MouseEvent("mouseup", opts));
  el.dispatchEvent(new MouseEvent("click", opts));
}

function clickByText(selector: string, label: string): void {
  const el = [...document.querySelectorAll<HTMLElement>(selector)].find((e) => e.textContent?.trim() === label);
  if (el === undefined) throw new Error(`demo: no ${selector} with text ${JSON.stringify(label)}`);
  synthClick(el);
}

interface Typer {
  start: number;
  end: number;
  text: string;
  pick: () => HTMLInputElement | HTMLTextAreaElement | null;
  n: number;
  el: HTMLInputElement | HTMLTextAreaElement | null;
}

const typers: Typer[] = [];

function setNativeValue(el: HTMLInputElement | HTMLTextAreaElement, value: string): void {
  const proto = el instanceof HTMLTextAreaElement ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
  const setter = Object.getOwnPropertyDescriptor(proto, "value")?.set;
  setter?.call(el, value);
  el.dispatchEvent(new Event("input", { bubbles: true }));
}

function applyTypers(): void {
  for (const ty of typers) {
    if (vnow < ty.start) continue;
    if (ty.el === null) {
      const el = ty.pick();
      if (el === null) continue;
      ty.el = el;
      el.focus();
    }
    const n = vnow >= ty.end ? ty.text.length : Math.floor(((vnow - ty.start) / (ty.end - ty.start)) * ty.text.length);
    if (n !== ty.n) {
      ty.n = n;
      setNativeValue(ty.el, ty.text.slice(0, n));
      try {
        ty.el.setSelectionRange(n, n);
      } catch {
        /* 有些输入类型不支持选区 */
      }
    }
  }
}

function buildActions(): void {
  const want = (name: string): boolean => CLIP === "full" || CLIP === name;
  if (want("dispatch")) {
    action(6_500, () => gotoHash("#term/m2"));
  }
  if (want("accept")) {
    action(36_000, () => gotoHash("#flow"));
  }
  if (want("tour")) {
    action(T.tourChanges, () => gotoHash("#changes/m2"));
    action(T.tourStaff, () => gotoHash("#staff/be-dev"));
  }
  if (want("onboard")) {
    action(ONBOARD.click, () => {
      const button = document.querySelector("#create-commander");
      if (button === null) throw new Error("demo: no Create Commander button");
      synthClick(button);
    });
    action(ONBOARD.openTerm, () => gotoHash("#term/m1"));
  }
  if (want("memory")) {
    action(T.memTab, () => clickByText('[role="tab"]', "Memory"));
    typers.push({
      start: T.memTitleStart,
      end: T.memTitleEnd,
      text: "Window reset must clear both counters",
      pick: () => document.querySelector<HTMLInputElement>('input[aria-label="Memory title"]'),
      n: 0,
      el: null,
    });
    typers.push({
      start: T.memTextStart,
      end: T.memTextEnd,
      text: "Clear count and window_start together. Add a regression test with a fake clock.",
      pick: () => document.querySelector<HTMLTextAreaElement>('textarea[aria-label="New memory"]'),
      n: 0,
      el: null,
    });
    action(T.memAdd, () => {
      const button = document.querySelector(".mem-add button.btn.primary");
      if (button === null) throw new Error("demo: no Add button");
      synthClick(button);
    });
  }
  actions.sort((x, y) => x.at - y.at);
}

// ---- 推进 ----

async function advance(target: number, fine: boolean): Promise<void> {
  if (target < vnow) throw new Error(`demo: seek(${target}) is behind the virtual clock (${vnow})`);
  for (;;) {
    const act = actions[actionIndex];
    const actAt = act !== undefined ? act.at : Infinity;
    const timerAt = nextTimerAt(target);
    const at = Math.min(actAt, timerAt);
    if (at === Infinity || at > target) break;
    if (at > vnow) vnow = at;
    if (act !== undefined && actAt <= timerAt) {
      actionIndex++;
      try {
        await act.run();
      } catch (error) {
        reportError(error);
      }
      tick(0);
      await settle(2);
    } else if (fine) {
      tick(0);
      await settle(1);
    } else {
      tick(0);
    }
  }
  vnow = target;
  tick(0);
  await settle(fine ? 4 : 6);
  tick(0);
  await settle(2);
  tick(0);
  if (fine) {
    await settle(1);
    tick(0);
  }
}

// ---- 入口 ----

export interface DemoHandle {
  /** 推进到虚拟时间 `ms`（只能往前走）。逐帧采集用 `seek(16.67…)`，跳着预览用 `jump(ms)`。 */
  seek(ms: number): Promise<void>;
  /** 粗跳到 `ms`：中间只跑定时器和动作，不逐次等 React 提交（比连续 seek 快得多）。 */
  jump(ms: number): Promise<void>;
  now(): number;
  errors: string[];
}

if (DEMO) {
  installClock();
  buildScripts();
  buildActions();
}

const demoHandleObject: DemoHandle = {
  seek: (ms) => advance(ms, true),
  jump: (ms) => advance(ms, false),
  now: () => vnow,
  errors,
};

(globalThis as { __demo?: DemoHandle | undefined }).__demo = DEMO ? demoHandleObject : undefined;
