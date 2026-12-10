// 每个 `/api/*` 一个函数，页面只调这里，不自己拼路径和请求头。
//
// 返回 `Reply<T>`：需要版本号的写操作（档案）从 `etag` 拿 `If-Match`。

import { request, type Reply } from "./client";
import type {
  ChangesDetail,
  ChangesList,
  CommitFiles,
  CommitLog,
  FileDiff,
  ImageBlob,
  Deleted,
  Renamed,
  ConfigView,
  Ended,
  Doc,
  FlowGraphReply,
  HireRequest,
  Hired,
  Instances,
  LintFinding,
  LogRecord,
  MemoryApplied,
  MemoryPatch,
  MemoryRow,
  Meta,
  NewMemory,
  OpenedShell,
  ProfileEdit,
  Aliased,
  SeenReply,
  Rendered,
  SavedDoc,
  StaffDetail,
  StaffSummary,
  TerminalCwd,
  TerminalScreen,
} from "./types";

function staffPath(name: string, sub = ""): string {
  return `/api/staff/${encodeURIComponent(name)}${sub}`;
}

/** `signal` 只在 `useAsync` 这类会取消的读取里传（切员工时 abort 在飞的请求）。 */
function get(signal?: AbortSignal): { signal?: AbortSignal } {
  return signal === undefined ? {} : { signal };
}

export const api = {
  meta(signal?: AbortSignal): Promise<Reply<Meta>> {
    return request<Meta>("/api/meta", get(signal));
  },

  lint(signal?: AbortSignal): Promise<Reply<LintFinding[]>> {
    return request<LintFinding[]>("/api/lint", get(signal));
  },

  instances(signal?: AbortSignal): Promise<Reply<Instances>> {
    return request<Instances>("/api/instances", get(signal));
  },

  /** 协作图的节点（§4.16）。只有协作图页调用。 */
  flowGraph(signal?: AbortSignal): Promise<Reply<FlowGraphReply>> {
    return request<FlowGraphReply>("/api/flow/graph", get(signal));
  },

  /** config.toml 的只读视图（设置页）。`env` / `headers` 只有键名。 */
  config(signal?: AbortSignal): Promise<Reply<ConfigView>> {
    return request<ConfigView>("/api/config", get(signal));
  },

  render(text: string): Promise<Reply<Rendered>> {
    return request<Rendered>("/api/render", { method: "POST", body: { text } });
  },

  staff: {
    list(signal?: AbortSignal): Promise<Reply<StaffSummary[]>> {
      return request<StaffSummary[]>("/api/staff", get(signal));
    },
    get(name: string, signal?: AbortSignal): Promise<Reply<StaffDetail>> {
      return request<StaffDetail>(staffPath(name), get(signal));
    },
    /** `POST /api/staff`（招聘）。`ifMatch` 用不到，profile.toml 是新建的。 */
    hire(body: HireRequest): Promise<Reply<Hired>> {
      return request<Hired>("/api/staff", { method: "POST", body });
    },
    /** `PUT /api/staff/<name>`：改 profile.toml，`ifMatch` 是 GET 拿到的版本。 */
    edit(name: string, body: ProfileEdit, ifMatch: string): Promise<Reply<StaffDetail>> {
      return request<StaffDetail>(staffPath(name), { method: "PUT", body, ifMatch });
    },
    /** `DELETE /api/staff/<name>`：删除员工（不可恢复），`confirm` 必须等于员工名。 */
    remove(name: string, confirm: string): Promise<Reply<Deleted>> {
      return request<Deleted>(staffPath(name), { method: "DELETE", body: { confirm } });
    },
    /** `POST /api/staff/<name>/rename`：改员工名（PLAN §4.28），有在岗实例、新名已占用时服务端拒绝。 */
    rename(name: string, newName: string): Promise<Reply<Renamed>> {
      return request<Renamed>(staffPath(name, "/rename"), { method: "POST", body: { name: newName } });
    },
  },

  memory: {
    list(name: string, signal?: AbortSignal): Promise<Reply<MemoryRow[]>> {
      return request<MemoryRow[]>(staffPath(name, "/memory"), get(signal));
    },
    add(name: string, body: NewMemory): Promise<Reply<MemoryApplied>> {
      return request<MemoryApplied>(staffPath(name, "/memory"), { method: "POST", body });
    },
    /** `patch` 只放改了的字段；`base` 是读到时的正文，服务端拿它判断有没有被别处改过。 */
    update(name: string, id: string, patch: MemoryPatch, base: string): Promise<Reply<MemoryApplied>> {
      return request<MemoryApplied>(staffPath(name, `/memory/${encodeURIComponent(id)}`), {
        method: "PUT",
        body: { ...patch, base },
      });
    },
    retire(name: string, id: string, base: string): Promise<Reply<MemoryApplied>> {
      return request<MemoryApplied>(staffPath(name, `/memory/${encodeURIComponent(id)}`), {
        method: "DELETE",
        body: { base },
      });
    },
    /** `op` 省略时撤销最近一条可撤销的日志。 */
    undo(name: string, op?: string): Promise<Reply<MemoryApplied>> {
      return request<MemoryApplied>(staffPath(name, "/memory/undo"), {
        method: "POST",
        body: op === undefined ? {} : { op },
      });
    },
    log(name: string, n: number, signal?: AbortSignal): Promise<Reply<LogRecord[]>> {
      return request<LogRecord[]>(staffPath(name, `/memory/log?n=${n}`), get(signal));
    },
  },

  /**
   * worktree 改动（ADR 0011，PLAN §4.40.3，只读）。地址原样拼（与终端接口一致）；查询参数逐个 `encodeURIComponent`。
   * 历史只用 `skip = 0`、加大 `limit` 从头重取。serve 没有这组接口时回 404，页面退化（`changes/useChanges.ts`）。
   */
  changes: {
    list(signal?: AbortSignal): Promise<Reply<ChangesList>> {
      return request<ChangesList>("/api/changes", get(signal));
    },
    detail(address: string, signal?: AbortSignal): Promise<Reply<ChangesDetail>> {
      return request<ChangesDetail>(`/api/changes/${address}`, get(signal));
    },
    log(address: string, skip: number, limit: number, signal?: AbortSignal): Promise<Reply<CommitLog>> {
      return request<CommitLog>(`/api/changes/${address}/log?skip=${skip}&limit=${limit}`, get(signal));
    },
    commitFiles(address: string, sha: string, signal?: AbortSignal): Promise<Reply<CommitFiles>> {
      return request<CommitFiles>(`/api/changes/${address}/files?commit=${encodeURIComponent(sha)}`, get(signal));
    },
    diff(
      address: string,
      file: { path: string; orig: string | null; commit: string | null; staged: boolean },
      signal?: AbortSignal,
    ): Promise<Reply<FileDiff>> {
      const query = [`path=${encodeURIComponent(file.path)}`];
      if (file.orig !== null) query.push(`orig=${encodeURIComponent(file.orig)}`);
      if (file.commit !== null) query.push(`commit=${encodeURIComponent(file.commit)}`);
      if (file.staged) query.push("staged=1");
      return request<FileDiff>(`/api/changes/${address}/diff?${query.join("&")}`, get(signal));
    },
    image(
      address: string,
      file: { path: string; orig: string | null; commit: string | null; staged: boolean; side: "old" | "new" },
      signal?: AbortSignal,
    ): Promise<Reply<ImageBlob>> {
      const query = [`path=${encodeURIComponent(file.path)}`, `side=${file.side}`];
      if (file.orig !== null) query.push(`orig=${encodeURIComponent(file.orig)}`);
      if (file.commit !== null) query.push(`commit=${encodeURIComponent(file.commit)}`);
      if (file.staged) query.push("staged=1");
      return request<ImageBlob>(`/api/changes/${address}/image?${query.join("&")}`, get(signal));
    },
  },

  terminal: {
    /**
     * 网页新开一个 shell（PLAN §4.26 WB1）：`cwd` 为 `null` 时由服务端用项目根。返回它的地址与名字；
     * 关掉它所在格子就结束它（`kill`），接回只按地址。
     */
    open(cwd: string | null): Promise<Reply<OpenedShell>> {
      return request<OpenedShell>("/api/terminals", { method: "POST", body: { cwd } });
    },
    /**
     * 终端画面的快照（M0）。地址原样拼：远端终端带 `/`（`wsl/t67`），转义后服务端反而认不出。
     * 实时画面走 WebSocket（`web/src/term/session/TermSessions.ts`），不经过这里。
     */
    screen(address: string, signal?: AbortSignal): Promise<Reply<TerminalScreen>> {
      return request<TerminalScreen>(`/api/terminals/${address}/screen`, get(signal));
    },
    /**
     * 终端此刻的目录（PLAN §4.26 WK4-cwd）：`/api/instances` 的 `cwd` 只是启动目录，这里读前台进程的
     * 实时目录（随 `cd` 变）。只认左栏列得出的地址，别的 409、未知 404。调用方按需取（开新 shell 前一次、
     * 标题栏跟着焦点和轮询），取失败退回启动目录、不报错。
     */
    cwd(address: string, signal?: AbortSignal): Promise<Reply<TerminalCwd>> {
      return request<TerminalCwd>(`/api/terminals/${address}/cwd`, get(signal));
    },
    /**
     * 结束这个终端（PLAN §4.23 第 16 项）：只认左栏列得出的地址，组头的上级终端会连带结束
     * 它下面的实例。不在列表里 / 已经结束 → 409，未知地址 → 404，`hc kill` 失败 → 502。
     */
    kill(address: string): Promise<Reply<Ended>> {
      return request<Ended>(`/api/terminals/${address}/kill`, { method: "POST", body: {} });
    },
    /**
     * 改显示名（`crew alias` 的网页入口，PLAN §4.8）：写 `crew.alias` label，实例名与地址不变；
     * `alias` 为 `null`/空白时删掉 label、回到实例名。判定与 `kill` 相同：只认左栏列得出的地址。
     */
    setAlias(address: string, alias: string | null): Promise<Reply<Aliased>> {
      return request<Aliased>(`/api/terminals/${address}/alias`, { method: "POST", body: { alias } });
    },
    /**
     * 已读（PLAN §4.23 第 18 项）：写 `herdr.seen=<turn>`，只往上写；`turn` 超过 hc 此刻的轮次 → 400。
     * 判定与 `kill` 相同：只认左栏列得出的地址。
     */
    markSeen(address: string, turn: number): Promise<Reply<SeenReply>> {
      return request<SeenReply>(`/api/terminals/${address}/seen`, { method: "POST", body: { turn } });
    },
  },

  docs: {
    profile(name: string, signal?: AbortSignal): Promise<Reply<Doc>> {
      return request<Doc>(staffPath(name, "/docs/profile"), get(signal));
    },
    saveProfile(name: string, text: string, ifMatch: string): Promise<Reply<SavedDoc>> {
      return request<SavedDoc>(staffPath(name, "/docs/profile"), {
        method: "PUT",
        body: { text },
        ifMatch,
      });
    },
  },
};
