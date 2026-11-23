# 库往下：数据与进程

库通过三个唯一出口接触外部：`src/agent/`（各 agent 的参数名）、`src/fsutil.rs`（受管文件写入）、`src/hc.rs`（调用 hc）。

```mermaid
flowchart TB
    K["库 crate crew<br/>profile · memory · handoff · prompt<br/>run · hire · lint · secrets"] --> AG["src/agent/<br/>pi / claude / codex 启动参数"]
    K -->|"StaffLock + 凭据扫描"| F["src/fsutil.rs<br/>原子写、文件锁"]
    K --> HC["src/hc.rs<br/>调用 hc CLI"]
    AG --> HC
    F --> D[("~/.crew<br/>profile · memory · handoffs")]
    F -->|"W1a 起"| T[("系统临时目录<br/>系统提示文件（仅当前用户）")]
    HC --> HD["herdr core<br/>终端 / PTY"]
    HD --> E["员工实例"]
    E -.->|"回头调用 crew：pi 走 CLI，claude / codex 走 MCP"| K
    E -.->|"启动时按 argv 里的路径读"| T
```

系统提示文件不在 `~/.crew`，也不在项目里（DESIGN 第 4、10、17 条）；位置、权限和清理规则以 PLAN §3.6 为准。

验证：AGENTS.md「目录归属」的三条“只有这里可以……”用 `git grep` 机械检查。
