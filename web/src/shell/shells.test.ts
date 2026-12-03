import assert from "node:assert/strict";
import { test } from "node:test";
import type { HcTerminal, Instances } from "../api/types.ts";
import type { Leaf } from "../workspace/model/tree.ts";
import type { Content, Sheet, Workspace } from "../workspace/model/sheets.ts";
import { NO_ENDS } from "./pendingEnd.ts";
import {
  closesFor,
  openFailure,
  shellAddresses,
  shellName,
  shellRows,
  onDutyAddresses,
  shellsEndedWith,
  shellsEndingOnClose,
  splitFrom,
  startDir,
  withOpenedShells,
} from "./shells.ts";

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
  // 只给要结束的地址，没有给确认框用的名字（交互模型 v2 C3：不问）；员工终端 t1、协作图只断开。
  assert.deepEqual(shellsEndedWith(sheet, shells), ["t9", "t8"]);
  assert.deepEqual(shellsEndedWith(sheet, new Set()), []);
  // 评审 P2：已经在结束的（「正在结束」集合里）不再结束一次，免得对着死地址 kill、弹 404。
  assert.deepEqual(shellsEndedWith(sheet, shells, new Set(["t9"])), ["t8"]);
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

test("a web shell running a staff member in the foreground only detaches on close", () => {
  // 用户 2026-12-03：网页 shell 里 `crew run` 了一个员工，关它的标签页不该把员工和 shell 一起结束。
  const at = (id: string, address: string): Leaf<Content> => ({ type: "leaf", id, content: { kind: "term", address, name: null } });
  const sheet: Sheet = {
    id: "s1",
    focus: "p1",
    title: null,
    pinned: false,
    preview: false,
    root: { type: "split", dir: "r", ratio: 0.5, a: at("p1", "t9"), b: at("p2", "t8") },
  };
  const shells = new Set(["t9", "t8"]);
  // t9 里正在跑员工：它在在岗列表里（带员工 label），关闭只断开；t8 是普通 shell，照旧结束。
  const running = shellsEndingOnClose(shells, onDutyAddresses([{ address: "t9" }, { address: "t1" }]));
  assert.deepEqual([...running], ["t8"]);
  assert.deepEqual(shellsEndedWith(sheet, running), ["t8"], "batch close ends only the plain shell");
  // 员工退出、label 摘掉之后 t9 回到 shell 身份：再关就结束它。
  const after = shellsEndingOnClose(shells, onDutyAddresses([{ address: "t1" }]));
  assert.deepEqual(shellsEndedWith(sheet, after), ["t9", "t8"]);
  // 没有谁在跑员工时原样返回同一个集合（不在每次轮询时换新对象）。
  assert.equal(shellsEndingOnClose(shells, onDutyAddresses([])), shells);
  assert.equal(shellsEndingOnClose(shells, onDutyAddresses([{ address: "t1" }])), shells);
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
