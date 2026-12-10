// worktree 改动的数据接口（crew-rs#327，ADR 0011）：徽标、侧栏、整页只认 `ChangesSource`，不自己拼 `/api/*`。
// 默认实现走 `api/endpoints.ts` 的 `/api/changes*`，外面套一层同时最多 2 个请求的限流（PLAN §4.40.5）；
// serve 没有这组接口时回 404，`useChanges.ts` 退化成「不可用」。

import { createContext, useContext } from "react";
import { api } from "../api/endpoints";
import type { ChangesDetail, ChangesList, CommitFiles, CommitLog, FileDiff, ImageBlob } from "../api/types";
import { limitedSource } from "./limiter";

export interface DiffRequest {
  path: string;
  /** 重命名的旧路径（ADR 0011 §3.6：取 diff 时必须带上，否则显示成新增）。 */
  orig: string | null;
  /** `null` = 工作区里还没提交的改动。 */
  commit: string | null;
  /** 已暂存组的那一份（`--cached`）；commit 里的文件为假。 */
  staged: boolean;
}

export interface ChangesSource {
  list(signal?: AbortSignal): Promise<ChangesList>;
  detail(address: string, signal?: AbortSignal): Promise<ChangesDetail>;
  /** 分支历史，新的在前；页面只用 `skip = 0`、加大 `limit`。 */
  log(address: string, skip: number, limit: number, signal?: AbortSignal): Promise<CommitLog>;
  commitFiles(address: string, sha: string, signal?: AbortSignal): Promise<CommitFiles>;
  diff(address: string, request: DiffRequest, signal?: AbortSignal): Promise<FileDiff>;
  /** 图片文件某一侧的字节（`side`：改动前 / 改动后）。 */
  image(address: string, request: DiffRequest & { side: "old" | "new" }, signal?: AbortSignal): Promise<ImageBlob>;
}

export const apiChangesSource: ChangesSource = {
  list: (signal) => api.changes.list(signal).then((reply) => reply.data),
  detail: (address, signal) => api.changes.detail(address, signal).then((reply) => reply.data),
  log: (address, skip, limit, signal) => api.changes.log(address, skip, limit, signal).then((reply) => reply.data),
  commitFiles: (address, sha, signal) => api.changes.commitFiles(address, sha, signal).then((reply) => reply.data),
  diff: (address, request, signal) => api.changes.diff(address, request, signal).then((reply) => reply.data),
  image: (address, request, signal) => api.changes.image(address, request, signal).then((reply) => reply.data),
};

const ChangesSourceContext = createContext<ChangesSource>(limitedSource(apiChangesSource, { concurrency: 2 }));
export function useChangesSource(): ChangesSource {
  return useContext(ChangesSourceContext);
}
