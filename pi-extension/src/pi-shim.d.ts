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

  export interface ExtensionContext {
    cwd: string;
    hasUI: boolean;
    ui: {
      notify(message: string, type?: "info" | "warning" | "error"): void;
      setStatus(key: string, text: string | undefined): void;
    };
    sessionManager: { getBranch(): SessionEntry[] };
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
    /** 本会话注册 MCP 服务器；名字被别的扩展占用、名字或配置非法时抛错。 */
    registerMcpServer(name: string, config: Record<string, unknown>): void;
    unregisterMcpServer(name: string): void;
    exec(
      command: string,
      args: string[],
      options?: { signal?: AbortSignal; timeout?: number; cwd?: string },
    ): Promise<ExecResult>;
  }
}
