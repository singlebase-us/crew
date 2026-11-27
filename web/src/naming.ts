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

/** 实例名去掉员工名前缀后剩下的部分（`architect-agent-flow` → `agent-flow`），区分同一员工的多个实例。 */
export function instanceSuffix(staff: string | null, instance: string | null): string {
  if (staff === null || instance === null || instance === staff) return "";
  return instance.startsWith(`${staff}-`) ? instance.slice(staff.length + 1) : instance;
}

export interface Names {
  /** profile 的 `title`；空白当作没有。 */
  title: string | null | undefined;
  /** 员工名（profile 的 `name`）。 */
  staff: string | null | undefined;
  /** 实例名（hc 终端名）。 */
  instance: string | null | undefined;
}

export interface Shown {
  /** 主名：title → 员工名 → 实例名；都没有时为 `null`。 */
  main: string | null;
  /** 实例后缀；主名已经是实例名时为空。 */
  suffix: string;
  /** 主名是不是 title（界面据此决定要不要再显示员工名、用不用等宽字体）。 */
  titled: boolean;
}

function filled(text: string | null | undefined): string | null {
  return text === null || text === undefined || text.trim() === "" ? null : text;
}

export function shownName(names: Names): Shown {
  const title = filled(names.title);
  const staff = filled(names.staff);
  const instance = filled(names.instance);
  const main = title ?? staff ?? instance;
  return { main, suffix: instanceSuffix(staff, instance), titled: title !== null };
}

/** 一行文字里的完整叫法（无障碍标签、悬浮提示首行）：`高级前端工程师 (term-view)`。 */
export function spokenName(shown: Shown): string | null {
  if (shown.main === null) return null;
  return shown.suffix === "" ? shown.main : `${shown.main} (${shown.suffix})`;
}

/** 在岗实例给人看的名字：按实例名找到员工，再取它的 title（左栏在岗树、终端页）。 */
export function shownInstance(
  instance: string | null | undefined,
  staffNames: readonly string[],
  titles: ReadonlyMap<string, string>,
): Shown {
  const staff = staffOfInstanceName(instance, staffNames);
  return shownName({ title: staff === null ? null : titles.get(staff), staff, instance });
}
