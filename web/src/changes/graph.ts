// 提交图的泳道分配（用户 2026-12-09：侧栏「历史」要画成 `git log --graph` 那样的图）。纯函数，`graph.test.ts` 测。
//
// 输入是 `git log` 的顺序（新的在前，子提交一定排在父提交前面），逐行扫一遍，维护「每条泳道在等哪个提交」：
// - 这一行的提交落在等它的那条泳道上；没有泳道在等它（分支的最新提交）就占第一条空泳道。
// - 别的泳道也在等它：那些线从上面汇进这个点（分叉点：两条分支从这里分出去）。
// - 第一个父提交接着用这条泳道（主线不换道）；其余父提交（合并进来的分支）已有泳道在等就连过去，没有就占一条空泳道。
// - 泳道空出来就留给后面复用，末尾的空泳道去掉。
// 每一行只记「上边沿有哪些线进来、下边沿有哪些线出去」，画的时候一行一块（`CommitGraph.tsx`），行与行在边沿接上。

export interface GraphCommit {
  sha: string;
  parents: readonly string[];
}

export interface GraphRow {
  sha: string;
  /** 这个提交的点在哪条泳道。 */
  lane: number;
  /** 从上边沿直穿到下边沿、不碰这个点的泳道。 */
  through: number[];
  /** 从上边沿汇进这个点的泳道（含它自己那条，如果上面有线连下来）。 */
  into: number[];
  /** 从这个点连到下边沿的泳道（每个父提交一条；第一个父提交在 `lane` 上）。 */
  out: number[];
}

export interface Graph {
  rows: GraphRow[];
  /** 最多同时有几条泳道（画布宽度按它算）。 */
  width: number;
}

export function graphRows(commits: readonly GraphCommit[]): Graph {
  let lanes: (string | null)[] = [];
  let width = 0;
  const rows: GraphRow[] = [];
  const free = (skip: number) => {
    const at = lanes.findIndex((value, i) => value === null && i !== skip);
    if (at >= 0) return at;
    lanes.push(null);
    return lanes.length - 1;
  };
  for (const commit of commits) {
    let lane = lanes.indexOf(commit.sha);
    const into = lanes.flatMap((value, i) => (value === commit.sha ? [i] : []));
    if (lane < 0) lane = free(-1);
    const through = lanes.flatMap((value, i) => (value !== null && value !== commit.sha ? [i] : []));
    for (const i of into) lanes[i] = null;
    const out: number[] = [];
    commit.parents.forEach((parent, index) => {
      if (index === 0) {
        // 主线父提交已经有别的泳道在等（两条分支在它那里会合）：仍然留在自己这条，到那一行再汇。
        lanes[lane] = parent;
        out.push(lane);
        return;
      }
      const waiting = lanes.indexOf(parent);
      if (waiting >= 0) {
        out.push(waiting);
        return;
      }
      const slot = free(lane);
      lanes[slot] = parent;
      out.push(slot);
    });
    width = Math.max(width, lanes.length, lane + 1);
    rows.push({ sha: commit.sha, lane, through, into, out });
    while (lanes.length > 0 && lanes[lanes.length - 1] === null) lanes = lanes.slice(0, -1);
  }
  return { rows, width };
}

/**
 * 泳道颜色按终端配色取（用户 2026-12-09：和终端的 ANSI 色对齐，主题切换时跟着变）。顺序：蓝、绿、黄、品红、青，
 * 再是它们的亮色；**红色不用**——提交图里的红线读起来像出错（用户要求放后或避开，这里选避开）。
 * 输入是终端主题的颜色表（xterm `ITheme` 那样的 `{ blue: "#…" }`），由 `App` 从 `term/themes.ts` 的 `resolveTheme`
 * 拿来传进来：`changes/` 不 import `term/`（`term/` → `shell/theme.ts`，`shell/` → `changes/`，直连会成环）。
 */
export const LANE_ANSI_ORDER = ["blue", "green", "yellow", "magenta", "cyan", "brightBlue", "brightGreen", "brightYellow", "brightMagenta", "brightCyan"] as const;

export function lanePalette(colors: Readonly<Record<string, unknown>>): string[] {
  return LANE_ANSI_ORDER.flatMap((key) => {
    const value = colors[key];
    return typeof value === "string" && value.trim() !== "" ? [value] : [];
  });
}
