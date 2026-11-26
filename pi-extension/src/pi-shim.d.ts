// 只给仓库根的 tsc 用：本扩展用到的那部分 pi 扩展 API（pi 1.6.1，docs/extensions.md）。
// 运行时由 pi 提供真包；仓库不把 pi 列为前端依赖，所以这里手写最小类型，用到新 API 时同步补。

declare module "@earendil-works/pi-coding-agent" {
  export interface SessionEntry {
    type: string;
    customType?: string;
    data?: unknown;
  }

  export interface ExecResult {
    stdout: string;
    stderr: string;
    code: number;
    killed: boolean;
  }

  export type RequestAuth =
    | { ok: true; apiKey?: string; headers?: Record<string, string>; env?: Record<string, string> }
    | { ok: false; error: string };

  export interface ExtensionContext {
    cwd: string;
    hasUI: boolean;
    model: unknown;
    thinkingLevel: unknown;
    ui: {
      notify(message: string, type?: "info" | "warning" | "error"): void;
      setStatus(key: string, text: string | undefined): void;
    };
    sessionManager: { getBranch(): SessionEntry[] };
    modelRegistry: { getApiKeyAndHeaders(model: unknown): Promise<RequestAuth> };
  }

  export interface CompactionPreparation {
    firstKeptEntryId: string;
    tokensBefore: number;
    previousSummary?: string;
  }

  export interface CompactionResult {
    summary: string;
    firstKeptEntryId: string;
    tokensBefore: number;
    estimatedTokensAfter?: number;
    usage?: unknown;
    details?: unknown;
  }

  export interface BeforeCompactEvent {
    preparation: CompactionPreparation;
    customInstructions?: string;
    reason: "manual" | "threshold" | "overflow";
    signal: AbortSignal;
  }

  /** pi 的 NormalizedBuildSystemPromptOptions 里本扩展用到的部分。 */
  export interface BuildSystemPromptOptions {
    sections: Record<string, string>;
  }

  export interface BeforeAgentStartEvent {
    systemPromptOptions: BuildSystemPromptOptions;
  }

  export interface ExtensionAPI {
    on(event: "session_start", handler: (event: { reason: string }, ctx: ExtensionContext) => unknown): void;
    on(event: "before_agent_start", handler: (event: BeforeAgentStartEvent, ctx: ExtensionContext) => unknown): void;
    on(event: "agent_settled", handler: (event: unknown, ctx: ExtensionContext) => unknown): void;
    on(event: "session_shutdown", handler: (event: { reason: string }, ctx: ExtensionContext) => unknown): void;
    on(
      event: "session_before_compact",
      handler: (
        event: BeforeCompactEvent,
        ctx: ExtensionContext,
      ) => Promise<{ compaction: CompactionResult } | undefined>,
    ): void;
    registerFlag(
      name: string,
      options: { description?: string; type: "boolean" | "string"; default?: boolean | string },
    ): void;
    getFlag(name: string): boolean | string | undefined;
    registerCommand(
      name: string,
      options: { description?: string; handler: (args: string, ctx: ExtensionContext) => Promise<void> },
    ): void;
    appendEntry(customType: string, data?: unknown): void;
    sendMessage(message: { customType: string; content: string; display: boolean }): void;
    exec(
      command: string,
      args: string[],
      options?: { signal?: AbortSignal; timeout?: number; cwd?: string },
    ): Promise<ExecResult>;
  }

  export function compact(
    preparation: CompactionPreparation,
    model: unknown,
    apiKey: string | undefined,
    headers?: Record<string, string>,
    customInstructions?: string,
    signal?: AbortSignal,
    thinkingLevel?: unknown,
    streamFn?: undefined,
    env?: Record<string, string>,
  ): Promise<CompactionResult>;
}
