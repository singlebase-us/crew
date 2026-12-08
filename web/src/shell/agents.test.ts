// 员工实例终端的判定（PLAN §4.26）：标签页用通用机器人字形，网页 shell 继续用命令行字形。

import assert from "node:assert/strict";
import { test } from "node:test";

import type { HcTerminal } from "../api/types.ts";
import { agentAddresses } from "./agents.ts";

const term = (address: string, fields: Partial<HcTerminal> = {}): HcTerminal => ({ address, ...fields });

test("agent terminals are the ones carrying an agent or staff label", () => {
  const agents = agentAddresses([
    term("t1", { agent: "pi", staff: "fe-dev" }),
    term("t2", { staff: "commander" }),
    term("t3", { agent: "claude" }),
    term("t4"),
  ]);
  assert.deepEqual([...agents].sort(), ["t1", "t2", "t3"]);
});

test("a web shell running a staff member in the foreground counts as an agent terminal", () => {
  // 网页 shell 里前台 `crew run`：同一地址既在 `shells`、也在 `terminals`（认领中）；标签按员工处理。
  assert.deepEqual([...agentAddresses([term("t20", { staff: "fe-dev" })])], ["t20"]);
});

test("no instance data yet leaves every terminal as a plain terminal", () => {
  // 还没查到实例数据：先画 `SquareTerminal`，数据到了再换，不闪成空白。
  assert.equal(agentAddresses(null).size, 0);
  assert.equal(agentAddresses(undefined).size, 0);
  assert.equal(agentAddresses([]).size, 0);
});
