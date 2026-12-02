import assert from "node:assert/strict";
import test from "node:test";

import {
  CWD_TICK_MS,
  FOCUSED_CWD_MS,
  LIVE_CWD_MS,
  SUBMIT_DEBOUNCE_MS,
  cwdFor,
  cwdWanted,
  dueSubmits,
  readCwd,
  SECOND_READ_MS,
  secondRead,
  reportedSinceSubmit,
  replyUseful,
  submitReadWanted,
  requestCwd,
  settleCwd,
  withCwd,
  withoutCwd,
} from "./liveCwd.ts";

test("the focused pane's directory is read first, then the rest on a slow timer", () => {
  const last = new Map<string, number>();
  // 第一次：聚焦的那一格和别的格子都要问。
  assert.deepEqual(cwdWanted("t1", ["t1", "t2"], last, 1_000), ["t1", "t2"]);
  // 刚问过的不再问；只有到点的才问。
  last.set("t1", 1_000);
  last.set("t2", 1_000);
  assert.deepEqual(cwdWanted("t1", ["t1", "t2"], last, 1_000 + LIVE_CWD_MS - 1, LIVE_CWD_MS, false, LIVE_CWD_MS), []);
  assert.deepEqual(cwdWanted("t1", ["t1", "t2"], last, 1_000 + LIVE_CWD_MS, LIVE_CWD_MS, false, LIVE_CWD_MS), ["t1", "t2"]);
});

test("switching focus reads that terminal right away even if it was just read", () => {
  const last = new Map([
    ["t1", 1_000],
    ["t2", 1_000],
  ]);
  // t2 刚问过，但用户刚切到它——立刻再问一次，标题栏不能停在旧目录上。
  assert.deepEqual(cwdWanted("t2", ["t1"], last, 1_500, 60_000, true, 60_000), ["t2"]);
  // 焦点没变时它照常按慢轮询走，不因为「聚焦着」就每轮都问（间隔由调用方给，见下一条测试）。
  assert.deepEqual(cwdWanted("t2", ["t1"], last, 1_500, 60_000, false, 60_000), []);
  // 聚焦的那一格不在开着的终端里（空工作区 / 协作图）时只问开着的那些。
  assert.deepEqual(cwdWanted(null, ["t1"], last, 1_500, 60_000, true, 60_000), []);
});

test("a directory read back is kept per address, and a failed read changes nothing", () => {
  let list: readonly { address: string; cwd: string }[] = [];
  list = withCwd(list, readCwd({ address: "t1", cwd: "/w/repo", source: "launch" }));
  assert.deepEqual(list, [{ address: "t1", cwd: "/w/repo" }]);
  // 同一个目录再读一次：对象不变，免得白白重渲染。
  assert.equal(
    withCwd(list, readCwd({ address: "t1", cwd: "/w/repo", source: "foreground" })),
    list,
  );
  // `cd` 之后读到新目录：替换掉旧的，不新增一条。
  list = withCwd(list, readCwd({ address: "t1", cwd: "/w/repo/src", source: "foreground" }));
  assert.deepEqual(list, [{ address: "t1", cwd: "/w/repo/src" }]);
  list = withCwd(list, readCwd({ address: "t2", cwd: "/tmp", source: "foreground" }));
  assert.deepEqual(list, [
    { address: "t1", cwd: "/w/repo/src" },
    { address: "t2", cwd: "/tmp" },
  ]);
});

test("a failed read forgets the address, so the launch directory shows again", () => {
  const list = withCwd([], readCwd({ address: "t1", cwd: "/w/repo/src", source: "foreground" }));
  assert.deepEqual(withoutCwd(list, "t1"), []);
  // 不在表里的地址：原对象返回，免得白白重渲染。
  assert.equal(withoutCwd(list, "t2"), list);
  assert.equal(cwdFor(withoutCwd(list, "t1"), "t1", "/w/repo"), "/w/repo");
});

test("the live directory wins, and the launch directory is the fallback when the read failed", () => {
  const list = [{ address: "t1", cwd: "/w/repo/src" }];
  assert.equal(cwdFor(list, "t1", "/w/repo"), "/w/repo/src");
  // 还没读到 / 读失败：用 `/api/instances` 里的启动目录，与 WK4 之前的表现一致。
  assert.equal(cwdFor(list, "t2", "/w/repo"), "/w/repo");
  // 两者都没有：标题栏不显示目录，新 shell 交给服务端用项目根。
  assert.equal(cwdFor(list, "t3", null), null);
});

test("the focused pane is read every 2 s and the others every 10 s", () => {
  const last = new Map([
    ["t1", 1_000],
    ["t2", 1_000],
  ]);
  // 1.9 秒后：谁都还没到点。
  assert.deepEqual(cwdWanted("t1", ["t1", "t2"], last, 1_000 + FOCUSED_CWD_MS - 100), []);
  // 2 秒后：只有聚焦的 t1 到点；t2 还要等 10 秒。
  assert.deepEqual(cwdWanted("t1", ["t1", "t2"], last, 1_000 + FOCUSED_CWD_MS), ["t1"]);
  // 焦点换到 t2：轮询间隔跟着换，t1 退回 10 秒。
  assert.deepEqual(cwdWanted("t2", ["t1", "t2"], last, 1_000 + FOCUSED_CWD_MS + 1), ["t2"]);
  // 10 秒后：两个都到点（t1 按 10 秒、t2 按 2 秒）。
  assert.deepEqual(cwdWanted("t2", ["t1", "t2"], last, 1_000 + LIVE_CWD_MS), ["t1", "t2"]);
  // 聚焦的格子不在开着的终端里时，开着的那些照旧按 10 秒走。
  assert.deepEqual(cwdWanted("t9", ["t1", "t2"], last, 1_000 + LIVE_CWD_MS), ["t1", "t2", "t9"]);
});

test("a submitted line asks once after the debounce", () => {
  const submits = new Map([["t1", 1_000]]);
  const asked = new Map<string, number>();
  // 还没到 150 ms：不问。
  assert.deepEqual(dueSubmits(submits, asked, 1_000 + SUBMIT_DEBOUNCE_MS - 1), []);
  assert.deepEqual(dueSubmits(submits, asked, 1_000 + SUBMIT_DEBOUNCE_MS), ["t1"]);
  // 问过之后（记在 `asked` 里）就不再问。
  asked.set("t1", 1_000 + SUBMIT_DEBOUNCE_MS);
  assert.deepEqual(dueSubmits(submits, asked, 1_000 + 5_000), []);
  // 一次 `cd` 里连按三次回车：只按最后一次算，一次只问一次。
  submits.set("t1", 2_000);
  submits.set("t1", 2_050);
  submits.set("t1", 2_100);
  assert.deepEqual(dueSubmits(submits, asked, 2_100 + SUBMIT_DEBOUNCE_MS), ["t1"]);
  asked.set("t1", 2_100 + SUBMIT_DEBOUNCE_MS);
  assert.deepEqual(dueSubmits(submits, asked, 2_100 + 5_000), []);
});

test("a second Enter while in flight asks again when the first answer arrives", () => {
  const inFlight = new Set<string>();
  const again = new Set<string>();
  // 第一次回车：现在发。
  assert.equal(requestCwd(inFlight, again, "t1"), true);
  assert.equal(inFlight.has("t1"), true);
  // 读还在路上又来一次回车：记下来，不并发发第二个。
  assert.equal(requestCwd(inFlight, again, "t1"), false);
  assert.equal(again.has("t1"), true);
  // 答复回来：要求再问一次。
  assert.equal(settleCwd(inFlight, again, "t1"), true);
  assert.equal(inFlight.has("t1"), false);
  // 再问一次之后答复回来：不用再问。
  assert.equal(requestCwd(inFlight, again, "t1"), true);
  assert.equal(settleCwd(inFlight, again, "t1"), false);
});

test("a directory reported by the terminal is shown at once", () => {
  let list: readonly { address: string; cwd: string }[] = [];
  list = withCwd(list, { address: "t1", cwd: "/w/repo" });
  // OSC 报上来的目录不用问接口，当场换掉标题栏。
  list = withCwd(list, { address: "t1", cwd: "/w/repo/src" });
  assert.deepEqual(list, [{ address: "t1", cwd: "/w/repo/src" }]);
  assert.equal(cwdFor(list, "t1", "/w/repo"), "/w/repo/src");
  // 报的是同一个目录：对象不变，免得白白重渲染。
  assert.equal(withCwd(list, { address: "t1", cwd: "/w/repo/src" }), list);
});

test("a directory reported in this turn wins over the read's answer", () => {
  // 还没按过回车（没有这一轮）：答复照用。
  assert.equal(replyUseful(undefined, 10_300), true);
  // 这一轮报过目录（回车之后）：答复可能是 `hc` 看到的前台目录（ssh 时是本地），丢掉。
  assert.equal(replyUseful(10_000, 10_300), false);
  // 报的是上一轮的事（回车之前），不算这一轮，答复照用。
  assert.equal(replyUseful(10_000, 9_600), true);
  assert.equal(reportedSinceSubmit(10_000, 10_300), true);
  assert.equal(reportedSinceSubmit(10_000, 10_000), false, "同一毫秒算上一轮");
  assert.equal(reportedSinceSubmit(undefined, 10_300), false, "没按过回车就谈不上这一轮");
});

test("the debounced read is followed by one more when this turn reported nothing and nothing changed", () => {
  assert.equal(SECOND_READ_MS, 500);
  assert.equal(secondRead(false, false), true, "no report this turn, nothing changed: hc may simply be behind");
  assert.equal(secondRead(false, true), false, "it already moved, no need");
  assert.equal(secondRead(true, false), false, "the terminal reported in this turn, so hc lag does not matter");
});

test("an agent pane does not read the directory when a message is submitted", () => {
  assert.equal(submitReadWanted(false), true, "a shell: the line may have been a cd");
  assert.equal(submitReadWanted(true), false, "an agent never reports OSC and its directory hardly moves");
});

test("the poll tick is fine enough for a 2 s focused interval", () => {
  // 一个节拍而不是两个定时器：2 秒的间隔在 500 ms 节拍下最多落到 2–2.5 秒，10 秒的最多 10–10.5 秒。
  assert.equal(CWD_TICK_MS, 500);
  const asked = new Map<string, number>([["a", 100]]);
  // 模拟节拍：第一次到点的时刻（相对上次发问）不晚于间隔 + 一个节拍。
  const firstDue = (interval: number): number => {
    for (let tick = 500; tick <= 20_000; tick += CWD_TICK_MS) {
      if (cwdWanted("a", [], asked, 100 + tick, 10_000, false, interval).length > 0) return tick;
    }
    return -1;
  };
  assert.equal(firstDue(2_000), 2_000, "focused pane: at most one tick late");
  assert.equal(firstDue(10_000), 10_000, "background pane: at most one tick late");
  // 差一点点不到点：不会提前问。
  assert.deepEqual(cwdWanted("a", [], asked, 100 + 1_999, 10_000, false, 2_000), []);
});
