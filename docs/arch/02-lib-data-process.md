# 库往下：数据与进程

库通过三个唯一出口接触外部：`src/agent/`（各 agent 的参数名）、`src/infra/fsutil.rs`（受管文件写入）、`src/hc.rs`（调用 hc）。

```mermaid
flowchart TB
    K["库 crate crew<br/>profile · memory · handoff · prompt<br/>run · hire · lint · secrets"] --> AG["src/agent/<br/>pi / claude / codex 启动参数"]
    K -->|"StaffLock + 凭据扫描"| F["src/infra/fsutil.rs<br/>原子写、文件锁"]
    K --> HC["src/hc.rs<br/>调用 hc CLI"]
    AG --> HC
    F --> D[("~/.crew<br/>profile · memory · handoffs")]
    F -->|"原生 Windows"| T[("%TEMP%\crew<br/>pi / claude 的系统提示文件")]
    HC --> HD["herdr core<br/>终端 / PTY"]
    HD --> E["员工实例"]
    E -.->|"回头调用 crew：pi 走 CLI，claude / codex 走 MCP"| K
    E -.->|"启动时按 argv 里的路径读"| T
```

只有原生 Windows 上的 pi、claude 写系统提示文件；Linux、macOS（含 WSL2）和 codex 仍把系统提示以文本参数交给 hc（DESIGN 第 17 条）。文件不在 `~/.crew`，也不在项目里（DESIGN 第 4、10 条）；位置、权限和清理规则以 PLAN §3.6 为准。

crew 不往 agent 的用户级 skill 目录写任何东西；crew 自带的 teamup 由用户自行安装（DESIGN 第 18 条，2026-11-24 撤销原方案）。

验证：AGENTS.md「目录归属」的三条“只有这里可以……”由 `src/arch_tests.rs` 检查（`cargo test arch_tests`）。
