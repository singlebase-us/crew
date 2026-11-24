// 每个 `/api/*` 一个函数，页面只调这里，不自己拼路径和请求头。
//
// 返回 `Reply<T>`：需要版本号的写操作（档案、交接）从 `etag` 拿 `If-Match`。

import { request, type Reply } from "./client";
import type {
  Archived,
  Doc,
  HandoffDoc,
  HandoffWritten,
  HireRequest,
  Hired,
  Instances,
  LintFinding,
  LogRecord,
  MemoryApplied,
  MemoryRow,
  Meta,
  NewMemory,
  ProfileEdit,
  Rendered,
  SavedDoc,
  SkillOutcome,
  SkillsReport,
  StaffDetail,
  StaffSummary,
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
    /** `DELETE /api/staff/<name>`：归档，`confirm` 必须等于员工名。 */
    archive(name: string, confirm: string): Promise<Reply<Archived>> {
      return request<Archived>(staffPath(name), { method: "DELETE", body: { confirm } });
    },
  },

  memory: {
    list(name: string, signal?: AbortSignal): Promise<Reply<MemoryRow[]>> {
      return request<MemoryRow[]>(staffPath(name, "/memory"), get(signal));
    },
    add(name: string, body: NewMemory): Promise<Reply<MemoryApplied>> {
      return request<MemoryApplied>(staffPath(name, "/memory"), { method: "POST", body });
    },
    update(name: string, id: string, text: string, base: string): Promise<Reply<MemoryApplied>> {
      return request<MemoryApplied>(staffPath(name, `/memory/${encodeURIComponent(id)}`), {
        method: "PUT",
        body: { text, base },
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
    handoff(name: string, signal?: AbortSignal): Promise<Reply<HandoffDoc>> {
      return request<HandoffDoc>(staffPath(name, "/docs/handoff"), get(signal));
    },
    saveHandoff(
      name: string,
      text: string,
      ifMatch: string,
    ): Promise<Reply<HandoffWritten>> {
      return request<HandoffWritten>(staffPath(name, "/docs/handoff"), {
        method: "PUT",
        body: { text },
        ifMatch,
      });
    },
    clearHandoff(name: string, ifMatch: string): Promise<Reply<HandoffWritten>> {
      return request<HandoffWritten>(staffPath(name, "/docs/handoff"), {
        method: "DELETE",
        ifMatch,
      });
    },
  },

  skills: {
    status(signal?: AbortSignal): Promise<Reply<SkillsReport>> {
      return request<SkillsReport>("/api/skills", get(signal));
    },
    install(agents?: string[]): Promise<Reply<SkillOutcome>> {
      return request<SkillOutcome>("/api/skills/install", {
        method: "POST",
        body: agents ? { agents } : {},
      });
    },
    uninstall(agents?: string[]): Promise<Reply<SkillOutcome>> {
      return request<SkillOutcome>("/api/skills/uninstall", {
        method: "POST",
        body: agents ? { agents } : {},
      });
    },
  },
};
