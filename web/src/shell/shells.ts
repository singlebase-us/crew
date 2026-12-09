// 网页新开的 shell（PLAN §4.26 WB1/WK4）：左栏「Shell」一组、格子的关闭语义、新 shell 的起点目录。
//
// 「是不是 shell」只有一个来源：`/api/instances` 的 `shells`（服务端按 `crew.shell=1` + 包装命令的 argv
// 认的，不管是哪一次打开的）。界面不自己猜，也不看终端名：`shell-<n>` 会被下一次开 shell 复用（评审 R1），
// 接回只按地址。
//
// 这里的纯函数只做数据形状的运算（要不要藏、关掉这个标签页会结束哪些 shell、从哪个目录起），
// 好让 `make web-test` 直接跑；`App` 只负责把结果交给 `api.terminal.open` / `kill`。

import type { HcTerminal, Instances } from "../api/types.ts";
import type { Msg, Params } from "../i18n/core.ts";
import { shownTerminal, spokenName } from "../naming.ts";
import { leaves } from "../workspace/model/tree.ts";
import type { Content, Sheet, Workspace } from "../workspace/model/sheets.ts";
import type { PendingEnds } from "./pendingEnd.ts";

/** 开 shell 失败的提示文案：和「结束终端失败」同一套写法（message + hint），hint 为空就不带括号。 */
export function openFailure(explained: { message: string; hint: string }): { msg: Msg; params: Params } {
  return explained.hint === ""
    ? { msg: "Could not open a shell: {message}", params: { message: explained.message } }
    : {
        msg: "Could not open a shell: {message} (hint: {hint})",
        params: { message: explained.message, hint: explained.hint },
      };
}

/** 结束一个终端时界面上怎么表现（与 `PaneTitle.closes` 同值）。 */
export type Closes = "detach" | "end";

/** 一个终端是不是网页新开的 shell（不在 `shells` 里、或读不到 `shells` 时为否）。 */
export function isShell(shells: ReadonlySet<string>, address: string): boolean {
  return shells.has(address);
}

const EMPTY: ReadonlySet<string> = new Set<string>();

/**
 * 「是不是 shell」的地址集合：服务端列的 `shells` 加上这次刚开出来的那几个。
 * 为什么要并上「刚开出来的」：`POST /api/terminals` 一回来用户就能看见这个格子，但 `/api/instances`
 * 要等下一次刷新（最多 3 秒）才把它算进 `shells`；这段空窗里格子会画成查看格（×、只断开），
 * 用户一点就把一个 shell 留在身后。开成功的那一段是我们自己知道的，没有猜的成分。
 */
export function withOpenedShells(listed: ReadonlySet<string>, opened: readonly string[]): ReadonlySet<string> {
  if (opened.length === 0 || opened.every((address) => listed.has(address))) return listed;
  return new Set([...listed, ...opened]);
}

/** `/api/instances` 的 `shells` → 地址集合；读不到（`null`）时是空集合。 */
export function shellAddresses(instances: Instances | null): ReadonlySet<string> {
  const shells = instances?.shells ?? null;
  if (shells === null) return EMPTY;
  return new Set(shells.map((terminal) => terminal.address));
}

/**
 * 退出时要不要按「网页 shell」处理（X1，用户 2026-12-09：网页 shell 非零退出不弹提示）。是网页 shell、且此刻
 * 不在在岗集合里才算：在它里面前台 `crew run` 的员工崩掉要弹，那种地址同时在 `shells` 与 `terminals` 里。
 */
export function exitsAsPageShell(
  shells: ReadonlySet<string>,
  onDuty: ReadonlySet<string>,
  address: string,
): boolean {
  return isShell(shells, address) && !onDuty.has(address);
}

/**
 * 跨轮询的网页 shell 集合（评审 P2-1）：`/api/instances` 的 `shells` 读不到（`null`、或 `WB1` 之前的 serve 没有
 * 这个键）时沿用上一次读到的，再并上这一次页面里刚开出来的（`next` 里那些我们自己也知道的地址）；读得到就以
 * 这一次为准，关掉的 shell 不再算。不沿用的话，服务端这一组偶尔读不到时网页 shell 自己退出会被当成员工实例
 * 弹提示。口径与 X4 的 `gone.ts::afterPoll` 一致：读不到是「不知道」，不是「一个都没有」。
 */
export function keptShells(
  previous: ReadonlySet<string>,
  next: ReadonlySet<string>,
  readable: boolean,
): ReadonlySet<string> {
  return readable ? next : withOpenedShells(previous, [...next]);
}

/**
 * 在岗列表里的地址（`/api/instances` 的 `terminals`，带 `crew=1` 的终端）。网页 shell 里前台 `crew run`
 * 期间，那个终端带着员工 label、也在这里（用户 2026-12-03，fix/sh-names）。
 */
export function onDutyAddresses(terminals: readonly { address: string }[]): ReadonlySet<string> {
  return terminals.length === 0 ? EMPTY : new Set(terminals.map((terminal) => terminal.address));
}

/**
 * 关闭时会结束的 shell：网页新开的 shell 里，**此刻**没有在前台跑员工的那些（用户 2026-12-03：「当关闭员工
 * tab 的时候，员工不退出」）。前台 `crew run` 期间终端在在岗列表里（`onDuty`），左栏把它画成员工行、Shell
 * 组里不再列（`shellRows` 用同一个 `onDuty`），关闭就按员工实例只断开查看；agent 退出、label 摘掉后它只剩
 * `shells` 身份，关闭照旧结束 shell。**单个格子**的关闭、标题栏的图标看这一个集合；整个标签页的关闭还要看
 * `sheetHasStaff`（用户 2026-12-04，见 `shellsEndedWith`）。
 */
export function shellsEndingOnClose(shells: ReadonlySet<string>, onDuty: ReadonlySet<string>): ReadonlySet<string> {
  if (onDuty.size === 0 || ![...shells].some((address) => onDuty.has(address))) return shells;
  return new Set([...shells].filter((address) => !onDuty.has(address)));
}

/**
 * 标签页里有没有员工格（用户 2026-12-04）：查看格里是在岗员工实例，包括网页 shell 里前台 `crew run` 的那种。
 * 判定与左栏同一个在岗集合（`onDutyAddresses(terminals)`），不另写一套。
 */
export function sheetHasStaff(sheet: Sheet, onDuty: ReadonlySet<string>): boolean {
  return leaves(sheet.root).some((leaf) => leaf.content.kind === "term" && onDuty.has(leaf.content.address));
}

/** shell 格关闭 = 结束这个 shell；查看格关闭 = 只断开（PLAN §4.26「两种格子」）。 */
export function closesFor(shell: boolean): Closes {
  return shell ? "end" : "detach";
}

/**
 * shell 在左栏与标题栏里的名字：用户起的显示名（`crew.alias`，`crew alias` 写的）优先，
 * 其次是终端名（`shell-<n>`），都没有时退回地址。
 */
export function shellName(terminal: {
  address: string;
  name?: string | null | undefined;
  alias?: string | null | undefined;
}): string {
  const alias = terminal.alias ?? null;
  if (alias !== null && alias !== "") return alias;
  const name = terminal.name ?? null;
  return name === null || name === "" ? terminal.address : name;
}

/**
 * 标签栏 / 面板标题栏上的名字（PLAN §4.26 S1、DESIGN 第 24 条）：网页 shell 里前台 `crew run` 时，
 * 同一个地址既在 `shells` 里、也在 `terminals` 里（认领中，PLAN §4.8）——这时按在岗实例取名，和左栏
 * 一致，而不是继续叫 `shell-<n>`；认领结束、label 摘掉后它只剩 `shells` 身份，回到 shell 名。
 *
 * `terminal` 是 `/api/instances` 的 `terminals` 行（含认领中的网页 shell）；`shell` 是同一地址的
 * shell 行（`instances.shells`，或刚开出来、还没被列出的那个）。都不是时返回 `null`，由调用方退回地址。
 */
export function terminalTabName(
  terminal: { name?: string | null; staff?: string | null; alias?: string | null } | undefined,
  shell: { address: string; name?: string | null | undefined; alias?: string | null | undefined } | undefined,
  staffNames: readonly string[],
  staffTitles: ReadonlyMap<string, string>,
): string | null {
  if (terminal !== undefined) {
    return spokenName(
      shownTerminal({ instance: terminal.name, staff: terminal.staff, alias: terminal.alias }, staffNames, staffTitles),
    );
  }
  if (shell === undefined) return null;
  return shellName(shell);
}

/**
 * 左栏「Shell」一组的行：正在结束的（乐观退出）先不画；`shells` 读不到时返回 `null`（调用方画「读不到」）。
 * `inStaffRows` 是已经在岗区列着的地址：同一个终端既是网页 shell 又在里面前台跑了员工（`crew run`）时
 * 只画那一行，Shell 组里不再重复（用户 2026-12-03；它仍在 `shells` 里，关闭仍然结束这个 shell）。
 * 没有要藏的地址时返回原数组，免得每次轮询都重排。
 */
export function shellRows(
  shells: readonly HcTerminal[] | null,
  pending: PendingEnds,
  inStaffRows: ReadonlySet<string> = EMPTY,
): readonly HcTerminal[] | null {
  if (shells === null) return null;
  if (pending.size === 0 && shells.every((terminal) => !inStaffRows.has(terminal.address))) return shells;
  const shown = shells.filter(
    (terminal) => !pending.has(terminal.address) && !inStaffRows.has(terminal.address),
  );
  return shown.length === shells.length ? shells : shown;
}

/**
 * 新 shell 的起点目录：聚焦的终端格子的 cwd（`/api/instances` 给的值）；聚焦的是协作图、员工页、
 * 设置或没有内容时返回 `null`，由服务端用项目根（PLAN §4.26「面板标题栏」）。
 */
export function startDir(content: Content | null, instances: Instances | null): string | null {
  if (content === null || content.kind !== "term" || instances === null) return null;
  const address = content.address;
  const terminal =
    instances.terminals.find((entry) => entry.address === address) ??
    (instances.shells ?? []).find((entry) => entry.address === address);
  return terminal?.cwd ?? null;
}

/**
 * 分屏时「按哪个内容取起点目录」：被点的那一格自己的内容，不是当前聚焦的内容。
 *
 * `workspace.focus(leafId)` 要下一次渲染才生效，分屏按钮的回调里读「当前聚焦的内容」拿到的是上一个聚焦格
 * ——键盘操作时尤其明显（鼠标按下时 `onPointerDownCapture` 已经先聚焦了，所以鼠标看不出来，WK4 评审 I2）。
 */
export function splitFrom(ws: Workspace, leafId: string): Content | null {
  for (const sheet of ws.sheets) {
    const leaf = leaves(sheet.root).find((entry) => entry.id === leafId);
    if (leaf !== undefined) return leaf.content;
  }
  return null;
}

/**
 * 关掉这个标签页会一起结束的 shell（PLAN §4.26 交互模型 v2 C3）：只有 shell 格算，查看格只断开。不问
 * （2026-12-01 取代「含 shell 先确认」；含正在跑前台程序的 shell 也不问，用户 2026-12-01 拍板），所以只给
 * 地址、不给名字。顺序按面板在标签页里的顺序。
 *
 * **标签页里至少有一个员工格时（`sheetHasStaff`）一个都不结束**（用户 2026-12-04：「如果一个 tab 里面至少
 * 有一个 agent，则关闭这个 tab 的时候，不允许关闭这个 tab 里面的其他 shell」）：只断开，shell 继续留在左栏
 * 「Shell」组里，可以再打开。没有员工的标签页照旧结束其中的 shell。单个 shell 格的关闭不走这里。
 *
 * `ending` 是「正在结束」集合：已经在结束的不再结束一次（评审 P2，2026-12-02）。调用方要在未保存检查
 * **之后**用最新的标签页、`shells` 与集合算：等确认框期间自己退出的 shell 已经被移出标签页，不会再对着
 * 死地址 `kill`、弹一次 404。
 */
export function shellsEndedWith(
  sheet: Sheet,
  shells: ReadonlySet<string>,
  onDuty: ReadonlySet<string>,
  ending: ReadonlySet<string> = EMPTY,
): string[] {
  if (sheetHasStaff(sheet, onDuty)) return [];
  return leaves(sheet.root).flatMap((leaf) =>
    leaf.content.kind === "term" && shells.has(leaf.content.address) && !ending.has(leaf.content.address)
      ? [leaf.content.address]
      : [],
  );
}
