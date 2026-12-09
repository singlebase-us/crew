import assert from "node:assert/strict";
import { test } from "node:test";
import type { HcTerminal, Instances } from "../api/types.ts";
import type { Leaf } from "../workspace/model/tree.ts";
import type { Content, Sheet, Workspace } from "../workspace/model/sheets.ts";
import { NO_ENDS } from "./pendingEnd.ts";
import {
  closesFor,
  exitsAsPageShell,
  keptShells,
  openFailure,
  shellAddresses,
  shellName,
  shellRows,
  onDutyAddresses,
  shellsEndedWith,
  shellsEndingOnClose,
  splitFrom,
  startDir,
  terminalTabName,
  withOpenedShells,
} from "./shells.ts";
import { sheetName } from "../workspace/view/sheetName.ts";

function instances(shells: HcTerminal[] | null): Instances {
  return { terminals: [], tree: [], shells };
}

function term(address: string, cwd: string | null, name: string | null = null): HcTerminal {
  return { address, cwd, name };
}

test("a page shell closes its pane, everything else only detaches", () => {
  assert.equal(closesFor(true), "end");
  assert.equal(closesFor(false), "detach");
});

test("shellRows hides a shell that is being ended and keeps the list object when nothing is hidden", () => {
  const rows = [term("t9", "/tmp", "shell-1"), term("t8", "/tmp", "shell-2")];
  assert.equal(shellRows(rows, NO_ENDS), rows);
  const hidden = shellRows(rows, new Set(["t9"]));
  assert.deepEqual(
    hidden?.map((row) => row.address),
    ["t8"],
  );
  // 读不到 `shells` 时是 `null`：左栏要画「读不到」，不是「没有」。
  assert.equal(shellRows(null, NO_ENDS), null);
});

test("shellRows hides the duplicate shell row while a staff member runs in it", () => {
  // 网页 shell 里前台 `crew run`：同一地址也在 `terminals[]`（在岗区），Shell 组里不再画一遍。
  const rows = [term("t20", "/tmp", "shell-1"), term("t8", "/tmp", "shell-2")];
  assert.deepEqual(
    shellRows(rows, NO_ENDS, new Set(["t20"]))?.map((row) => row.address),
    ["t8"],
  );
  assert.equal(shellRows(rows, NO_ENDS, new Set(["t30"])), rows, "没被在岗区列着的照旧在 Shell 组");
});

test("a shell is recognised by the address list, and its name falls back to the address", () => {
  const shells = shellAddresses(instances([term("t9", "/tmp", "shell-1"), term("t8", "/tmp")]));
  assert.deepEqual([...shells], ["t9", "t8"]);
  assert.equal(shellName({ address: "t9", name: "shell-1" }), "shell-1");
  assert.equal(shellName({ address: "t8", name: null }), "t8");
  assert.equal(shellName({ address: "t9", name: "shell-1", alias: "构建日志" }), "构建日志");
  assert.equal(shellName({ address: "t9", name: "shell-1", alias: "" }), "shell-1", "空 label 不算名字");
  assert.equal(shellAddresses(instances(null)).size, 0);
});

test("a new shell starts in the cwd of the terminal the page is looking at", () => {
  const data: Instances = {
    terminals: [term("t1", "/home/u/crew-rs")],
    tree: [],
    shells: [term("t9", "/tmp/deep", "shell-1")],
  };
  assert.equal(startDir({ kind: "term", address: "t1", name: null }, data), "/home/u/crew-rs");
  assert.equal(startDir({ kind: "term", address: "t9", name: "shell-1" }, data), "/tmp/deep");
  // 协作图、员工页、设置、空工作区都没有 cwd 可言：让服务端用项目根。
  assert.equal(startDir({ kind: "flow" }, data), null);
  assert.equal(startDir({ kind: "staff", name: "alice" }, data), null);
  assert.equal(startDir({ kind: "settings", section: null }, data), null);
  assert.equal(startDir(null, data), null);
  // 列表还没回来时也不猜。
  assert.equal(startDir({ kind: "term", address: "t1", name: null }, null), null);
});

test("a split takes the cwd of the pane that was split, not of the pane focused before it", () => {
  // 评审 I2：键盘按「向右分屏」时焦点还在别的格子上，`workspace.focus` 要下一次渲染才生效。
  const at = (id: string, content: Content): Leaf<Content> => ({ type: "leaf", id, content });
  const ws: Workspace = {
    sheets: [
      {
        id: "s1",
        focus: "p1",
        title: null,
        pinned: false, preview: false,
        root: {
          type: "split",
          dir: "r",
          ratio: 0.5,
          a: at("p1", { kind: "term", address: "t1", name: null }),
          b: at("p2", { kind: "term", address: "t3", name: "shell-2" }),
        },
      },
    ],
    active: "s1",
    recent: ["s1"],
    seq: 4,
  };
  const data: Instances = {
    terminals: [term("t1", "/home/u/crew-rs")],
    tree: [],
    shells: [term("t3", "/tmp", "shell-2")],
  };
  // 焦点在 t1，但分的是 t3 那一格：起点目录必须是 /tmp。
  assert.equal(startDir(splitFrom(ws, "p2"), data), "/tmp");
  assert.equal(startDir(splitFrom(ws, "p1"), data), "/home/u/crew-rs");
  // 找不到的格子（刚被关掉）不猜，让服务端用项目根。
  assert.equal(splitFrom(ws, "p9"), null);
  assert.equal(startDir(splitFrom(ws, "p9"), data), null);
});

test("closing a tab with shells asks nothing and ends exactly those shells", () => {
  const at = (id: string, content: Content): Leaf<Content> => ({ type: "leaf", id, content });
  const sheet: Sheet = {
    id: "s1",
    focus: "p1",
    title: null,
    pinned: false, preview: false,
    root: {
      type: "split",
      dir: "r",
      ratio: 0.5,
      a: at("p1", { kind: "term", address: "t1", name: null }),
      b: {
        type: "split",
        dir: "c",
        ratio: 0.5,
        a: at("p2", { kind: "term", address: "t9", name: "shell-1" }),
        b: {
          type: "split",
          dir: "r",
          ratio: 0.5,
          a: at("p3", { kind: "term", address: "t8", name: null }),
          b: at("p4", { kind: "flow" }),
        },
      },
    },
  };
  const shells = new Set(["t9", "t8"]);
  // 只给要结束的地址，没有给确认框用的名字（交互模型 v2 C3：不问）；页里没有员工格（在岗集合空）时
  // 员工终端 t1、协作图只断开。
  assert.deepEqual(shellsEndedWith(sheet, shells, new Set()), ["t9", "t8"]);
  assert.deepEqual(shellsEndedWith(sheet, new Set(), new Set()), []);
  // 评审 P2：已经在结束的（「正在结束」集合里）不再结束一次，免得对着死地址 kill、弹 404。
  assert.deepEqual(shellsEndedWith(sheet, shells, new Set(), new Set(["t9"])), ["t8"]);
});

test("a shell that would not open says why and what to try, like the other terminal failures", () => {
  assert.deepEqual(openFailure({ message: "cwd is not a directory", hint: "pass an absolute path" }), {
    msg: "Could not open a shell: {message} (hint: {hint})",
    params: { message: "cwd is not a directory", hint: "pass an absolute path" },
  });
  assert.deepEqual(openFailure({ message: "hc is not reachable", hint: "" }), {
    msg: "Could not open a shell: {message}",
    params: { message: "hc is not reachable" },
  });
});

test("a shell opened from the page counts as a shell before /api/instances catches up", () => {
  const listed = shellAddresses(instances([term("t30s", "/tmp", "shell-1")]));
  // 刚开出来的 `t9` 还不在 `shells` 里：也得按 shell 画（⏻、关闭 = 结束）。
  const before = withOpenedShells(listed, ["t9"]);
  assert.deepEqual([...before].sort(), ["t30s", "t9"]);
  // 服务端列进来了就回到原集合，免得每次轮询都造新对象。
  assert.equal(withOpenedShells(listed, ["t30s"]), listed);
  assert.equal(withOpenedShells(listed, []), listed);
});

test("a page shell still counts as a shell when the shell list is unreadable", () => {
  // 评审 P2-1：`/api/instances` 的 `shells` 读不到是「不知道」，不是「一个都没有」。
  const listed = shellAddresses(instances([term("t30s", "/tmp", "shell-1")]));
  const unreadable = withOpenedShells(shellAddresses(instances(null)), ["t9"]);
  assert.deepEqual([...keptShells(listed, unreadable, false)].sort(), ["t30s", "t9"]);
  // 没有新开出来的就原样沿用，不造新对象。
  assert.equal(keptShells(listed, shellAddresses(instances(null)), false), listed);
  // 读得到就以这一次为准：已经关掉的 shell 不再算。
  assert.deepEqual([...keptShells(listed, shellAddresses(instances([])), true)], []);
});

test("a page shell exiting is not announced, but one with a staff member on duty is", () => {
  const shells = shellAddresses(instances([term("t30s", "/tmp", "shell-1"), term("t9", "/tmp", "shell-2")]));
  const idle = onDutyAddresses([]);
  // 网页 shell 自己退出：不弹（用户 2026-12-09）。
  assert.equal(exitsAsPageShell(shells, idle, "t30s"), true);
  assert.equal(exitsAsPageShell(shells, idle, "t9"), true);
  // 在它里面前台 `crew run` 的员工崩掉：地址同时在 `shells` 与 `terminals` 里，按员工实例算，要弹。
  assert.equal(exitsAsPageShell(shells, onDutyAddresses([term("t30s", "/tmp", null)]), "t30s"), false);
  // 不是 shell 的地址（员工实例、派活的终端）照旧。
  assert.equal(exitsAsPageShell(shells, idle, "t77"), false);
});

test("a tab with a staff member keeps every shell in it on close", () => {
  // 用户 2026-12-04：一个 tab 里至少有一个 agent 时，关闭这个 tab 不结束里面的其它 shell。
  const at = (id: string, address: string): Leaf<Content> => ({ type: "leaf", id, content: { kind: "term", address, name: null } });
  const withStaff: Sheet = {
    id: "s1",
    focus: "p1",
    title: null,
    pinned: false,
    preview: false,
    root: {
      type: "split",
      dir: "r",
      ratio: 0.5,
      a: at("p1", "t1"),
      b: {
        type: "split",
        dir: "c",
        ratio: 0.5,
        a: at("p2", "t9"),
        b: at("p3", "t8"),
      },
    },
  };
  const shells = new Set(["t9", "t8"]);
  const onDuty = onDutyAddresses([{ address: "t1" }]);
  // 员工格在、两个 shell 都在：一个也不结束，之后都留在左栏「Shell」组里可以再打开。
  assert.deepEqual(shellsEndedWith(withStaff, shells, onDuty), []);
  // 员工格本身就是网页 shell（前台 `crew run`）：同样算有员工格。
  const runningShell: Sheet = {
    ...withStaff,
    root: { type: "split", dir: "r", ratio: 0.5, a: at("p1", "t9"), b: at("p2", "t8") },
  };
  assert.deepEqual(shellsEndedWith(runningShell, shells, onDutyAddresses([{ address: "t9" }])), []);
  // 员工退出、label 摘掉之后没有员工格：照旧结束两个 shell。
  assert.deepEqual(shellsEndedWith(withStaff, shells, new Set()), ["t9", "t8"]);
});

test("closing all tabs decides per tab whether its shells end", () => {
  // 用户 2026-12-04：右键「关闭全部」逐个标签页判断；有员工的页留着 shell，没有的照旧结束。
  const at = (id: string, address: string): Leaf<Content> => ({ type: "leaf", id, content: { kind: "term", address, name: null } });
  const staffTab: Sheet = {
    id: "s1",
    focus: "p1",
    title: null,
    pinned: false,
    preview: false,
    root: { type: "split", dir: "r", ratio: 0.5, a: at("p1", "t1"), b: at("p2", "t9") },
  };
  const plainTab: Sheet = {
    id: "s2",
    focus: "p3",
    title: null,
    pinned: false,
    preview: false,
    root: { type: "split", dir: "r", ratio: 0.5, a: at("p3", "t2"), b: at("p4", "t8") },
  };
  const shells = new Set(["t9", "t8"]);
  const onDuty = onDutyAddresses([{ address: "t1" }]);
  const ended = [staffTab, plainTab].flatMap((sheet) => shellsEndedWith(sheet, shells, onDuty));
  assert.deepEqual(ended, ["t8"], "only the tab without staff ends its shell");
});

test("the sidebar and the close rule use the same on-duty set", () => {
  // 左栏 Shell 组藏掉的那一行（在岗区已经列着），正是关闭时不结束的那一个。
  const onDuty = onDutyAddresses([{ address: "t9" }]);
  const listed: HcTerminal[] = [
    { address: "t9", name: "shell-1", state: "live" } as HcTerminal,
    { address: "t8", name: "shell-2", state: "live" } as HcTerminal,
  ];
  const rows = shellRows(listed, NO_ENDS, onDuty)?.map((terminal) => terminal.address);
  assert.deepEqual(rows, ["t8"]);
  assert.deepEqual([...shellsEndingOnClose(new Set(["t9", "t8"]), onDuty)], rows);
});

test("a shell claimed by a staff member takes the staff's name on its tab, not the shell name", () => {
  // 用户 2026-12-04：网页 shell 里前台 `crew run` 之后，左栏已经是员工名，标签页却还叫 `shell-1`。
  const titles = new Map([["commander", "lead"]]);
  const claimed = { name: "shell-1", staff: "commander", alias: null };
  assert.equal(terminalTabName(claimed, { address: "t20", name: "shell-1" }, ["commander"], titles), "lead");
  // `crew alias` 起的显示名优先于 title，和左栏一致。
  assert.equal(
    terminalTabName({ ...claimed, alias: "boss" }, { address: "t20", name: "shell-1" }, ["commander"], titles),
    "boss",
  );
  // 员工不在名单里时也按 `crew.staff` 叫，不回退到 `shell-1`。
  assert.equal(
    terminalTabName({ ...claimed, staff: "ghost" }, { address: "t20", name: "shell-1" }, ["commander"], titles),
    "ghost",
  );
});

test("the tab goes back to the shell name after the claim ends", () => {
  // agent 退出、label 摘掉：同一地址只剩 `shells` 身份。
  assert.equal(
    terminalTabName(undefined, { address: "t20", name: "shell-1", alias: null }, ["commander"], new Map()),
    "shell-1",
  );
  assert.equal(
    terminalTabName(undefined, { address: "t20", name: null, alias: "logs" }, [], new Map()),
    "logs",
    "用 crew alias 起过名的 shell 仍然显示它",
  );
  assert.equal(terminalTabName(undefined, undefined, [], new Map()), null, "查不到时由调用方退回地址");
});

test("a tab renamed by the user keeps its name when the shell is claimed", () => {
  const leaf = (address: string): Leaf<Content> => ({
    type: "leaf",
    id: "p1",
    content: { kind: "term", address, name: null },
  });
  const sheet: Sheet = {
    id: "s1",
    focus: "p1",
    title: "build",
    pinned: false,
    preview: false,
    root: leaf("t20"),
  };
  const label = (): string =>
    terminalTabName(
      { name: "shell-1", staff: "commander", alias: null },
      { address: "t20", name: "shell-1" },
      ["commander"],
      new Map([["commander", "lead"]]),
    ) ?? "t20";
  assert.equal(sheetName(sheet, label), "build");
  // 清空用户起的名字后，回到认领中的员工名。
  assert.equal(sheetName({ ...sheet, title: null }, label), "lead");
});
