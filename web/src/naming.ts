// 名字分层（DESIGN 第 24 条）：title 给人看，员工名给数据，hc 地址给机器。
//
// 协作图节点、左栏在岗树、终端页都从这里取「给人看的名字」，所以地址不会出现在返回值里：
// 什么名字都没有时主名是 `null`，由界面换成「未命名」，地址只进悬浮提示。
// 纯函数，不引 React；`make web-test` 里测。

/** 实例名默认是 `<员工>-<项目>`；取能匹配上的最长员工名。 */
export function staffOfInstanceName(instance: string | null | undefined, staffNames: readonly string[]): string | null {
  const name = instance ?? "";
  let best: string | null = null;
  for (const candidate of staffNames) {
    if ((name === candidate || name.startsWith(`${candidate}-`)) && (best === null || candidate.length > best.length)) {
      best = candidate;
    }
  }
  return best;
}

/**
 * 实例名去掉员工名前缀后剩下的部分（`architect-agent-flow` → `agent-flow`），区分同一员工的多个实例。
 * 终端名不是这个员工的实例名时（网页 shell `shell-<n>` 里前台跑了 `crew run`，用户 2026-12-03）
 * 是空：名字里的那一段不是这个员工的实例，当后缀显示会让人以为实例叫 `shell-1`。
 */
export function instanceSuffix(staff: string | null, instance: string | null): string {
  if (staff === null || instance === null || instance === staff) return "";
  if (!instance.startsWith(`${staff}-`)) return "";
  return instance.slice(staff.length + 1);
}

export interface Names {
  /** profile 的 `title`；空白当作没有。 */
  title: string | null | undefined;
  /** 员工名（profile 的 `name`）。 */
  staff: string | null | undefined;
  /** 实例名（hc 终端名）。 */
  instance: string | null | undefined;
  /** 用户起的显示名（`crew.alias` label）；空白当作没有。 */
  alias?: string | null | undefined;
}

export interface Shown {
  /** 主名：显示名 → title → 员工名 → 实例名；都没有时为 `null`。 */
  main: string | null;
  /** 实例后缀；主名已经是实例名、或已经用显示名替代整个后缀时为空。 */
  suffix: string;
  /** 主名是不是用户给的名字（title / 显示名）：界面据此决定要不要再显示员工名、用不用等宽字体。 */
  titled: boolean;
}

function filled(text: string | null | undefined): string | null {
  return text === null || text === undefined || text.trim() === "" ? null : text;
}

export function shownName(names: Names): Shown {
  const alias = filled(names.alias);
  const title = filled(names.title);
  const staff = filled(names.staff);
  const instance = filled(names.instance);
  // 改过名的实例（`crew alias` 写的 `crew.alias`）：显示名替代整个实例后缀，按「有名字」渲染。
  // 真名还在悬浮提示里，按名接回工作区时也仍用 `name`（App.tsx 的 `terminalName`）。
  if (alias !== null) return { main: alias, suffix: "", titled: true };
  const main = title ?? staff ?? instance;
  return { main, suffix: instanceSuffix(staff, instance), titled: title !== null };
}

/** 一行文字里的完整叫法（无障碍标签、悬浮提示首行）：`高级前端工程师 (term-view)`。 */
export function spokenName(shown: Shown): string | null {
  if (shown.main === null) return null;
  return shown.suffix === "" ? shown.main : `${shown.main} (${shown.suffix})`;
}

/** 在岗实例的名：终端名（可能有）和 `crew.staff` label 补出来的员工名。 */
export interface InstanceNames {
  /** 实例名（hc 终端名）；没有名字时为 `null`（前台 `crew run` 的终端）。 */
  instance: string | null | undefined;
  /** 服务端从 `crew.staff` label 读到的员工名（PLAN §4.8）；没有这个字段时是 `undefined`。 */
  staff?: string | null | undefined;
  /** 服务端从 `crew.alias` label 读到的显示名（`crew alias` 写的）；没有这个字段时是 `undefined`。 */
  alias?: string | null | undefined;
}

/**
 * 在岗实例给人看的名字：员工名优先用 `crew.staff`（前台 `crew run` 的终端没有名字，
 * hc 不能改名，只能加 label），其次按实例名推；再取它的 title（左栏在岗树、组头、终端页）。
 * 用户改过名（`crew.alias`）时显示名优先，员工名仍只从实例名与 `crew.staff` 推——
 * 显示名是用户自己起的，拿来推会认错员工。
 */
export function shownTerminal(
  names: InstanceNames,
  staffNames: readonly string[],
  titles: ReadonlyMap<string, string>,
): Shown {
  const staff = filled(names.staff) ?? staffOfInstanceName(names.instance, staffNames);
  return shownName({
    alias: names.alias,
    title: staff === null ? null : titles.get(staff),
    staff,
    instance: names.instance,
  });
}

/**
 * 行上跟在主名后面的小字：实例后缀；终端没有名字时用员工名（`crew.staff`）——前台 `crew run`
 * 的终端没有实例名，光有 title 认不出是谁的。主名已经是员工名（没有 title）时不重复。
 */
export function shownNote(shown: Shown, names: InstanceNames): string {
  if (shown.suffix !== "") return shown.suffix;
  // 用户起的显示名就是主名：右边补员工名，和协作图节点上的两行一致（认得出是谁的实例）。
  if (filled(names.alias) !== null) return filled(names.staff) ?? "";
  if (!shown.titled || filled(names.instance) !== null) return "";
  return filled(names.staff) ?? "";
}

/** 只有实例名可推时的 `shownTerminal`（例如协作图的其它终端）。 */
export function shownInstance(
  instance: string | null | undefined,
  staffNames: readonly string[],
  titles: ReadonlyMap<string, string>,
): Shown {
  return shownTerminal({ instance, staff: null }, staffNames, titles);
}

/** 根节点（组头）的目录最多这么多列宽（用户 2026-12-02：「过长中间省略」）。 */
export const ROOT_PATH_MAX = 40;

/**
 * 目录名给人看（用户 2026-12-02 更正）：只取最后一段，不显示整条路径、也不用 `~` 缩写——
 * `/home/p3g4s` 显示 `p3g4s`，`/home/u/pcxx/ezjoin-platform/` 显示 `ezjoin-platform`。
 * 根（`/`、`C:\`）没有最后一段，原样显示；超过 40 列的名字中间省略。
 */
export function dirName(cwd: string): string | null {
  const name = lastDir(cwd);
  return name === null ? null : middle(name, ROOT_PATH_MAX);
}

/** 目录名不省略：左栏组头要完整显示 `title · 目录`（用户 2026-12-08），放不下由界面折行。 */
export function dirNameFull(cwd: string): string | null {
  return lastDir(cwd);
}

function lastDir(cwd: string): string | null {
  const path = cwd.trim();
  if (path === "") return null;
  const trimmed = path.replace(/[\\/]+$/, "");
  if (trimmed === "") return path.includes("\\") ? "\\" : "/";
  if (/^[A-Za-z]:$/.test(trimmed)) return `${trimmed}\\`;
  const cut = Math.max(trimmed.lastIndexOf("/"), trimmed.lastIndexOf("\\"));
  const name = cut === -1 ? trimmed : trimmed.slice(cut + 1);
  return name === "" ? null : name;
}

/** 中间省略：头尾各留一部分（`~/pcxx/…/ezjoin-platform`），码点计长度，不劈代理对。 */
function middle(text: string, max: number): string {
  const chars = [...text];
  if (chars.length <= max) return text;
  const head = Math.max(6, Math.ceil((max - 1) * 0.45));
  const tail = Math.max(4, max - 1 - head);
  return `${chars.slice(0, head).join("")}…${chars.slice(chars.length - tail).join("")}`;
}

/**
 * 根节点（组头）的显示名（用户 2026-12-02）：`title · 所在目录`。目录还不知道（`/cwd` 还没回来）时
 * 只给 name/title；两者都没有时返回 `null`，界面照旧写「未命名」。
 */
/**
 * 组头（根节点）的名字：员工 title 优先，其次终端名，最后才只剩目录（用户 2026-12-02）。
 *
 * 左栏与协作图共用这一个判断——终端名不是员工名（`owner === null`）时也要保留它，否则同一个根节点
 * 在左栏显示「（未命名）」、在协作图显示 `commander`（评审 P2）。
 */
export function rootName(
  staffTitle: string | null | undefined,
  instanceName: string | null | undefined,
  cwd: string | null | undefined,
  options: { fullDir?: boolean } = {},
): string | null {
  return rootLabel(staffTitle ?? instanceName ?? null, cwd, options);
}

/**
 * 根节点的「名字 · 目录」：名字见 `rootName`，目录只取最后一段（`dirName`）。
 * `fullDir` 时不中间省略目录（左栏组头用，用户 2026-12-08，放不下由界面折行）。
 */
export function rootLabel(
  title: string | null | undefined,
  cwd: string | null | undefined,
  options: { fullDir?: boolean } = {},
): string | null {
  const name = filled(title);
  const dir = cwd === null || cwd === undefined ? null : options.fullDir === true ? dirNameFull(cwd) : dirName(cwd);
  if (name === null) return dir;
  return dir === null ? name : `${name} · ${dir}`;
}

/**
 * 左栏在岗实例行的小字：有「在干什么」（`crew.doing`）时就返回它（`doing: true`），代替实例后缀；
 * 界面上它放在名字下面一行、折行显示全文（用户 2026-12-08，推翻 2026-12-03 的「一行，不要两行」）。
 * 没有 doing 时照旧是 `shownNote`（实例后缀，或没有终端名时的员工名），跟在名字后面同一行。
 */
export function instanceNote(shown: Shown, names: InstanceNames, doing: string | null): { text: string; doing: boolean } {
  if (doing !== null && doing !== "") return { text: doing, doing: true };
  return { text: shownNote(shown, names), doing: false };
}
