# 网页新开 shell 与终端历史：后端归属

DESIGN 第 29 条（新开 shell）、第 28 条（切回标签页保留滚动历史），PLAN §4.26 WB1、WB2。serve 只校验和路由，判断在库，调用 hc 只在 `src/hc/`。

```mermaid
flowchart LR
    PAGE["网页<br/>+ / Ctrl+Shift+T / 分屏按钮"] -->|"POST /api/terminals {cwd}"| SERVE["src/serve/<br/>guard + 写请求校验 + 路由"]
    PAGE -->|"GET …/ws?cols&rows&history"| SERVE
    SERVE --> SHELL["src/shell.rs（L3）<br/>cwd 校验 · 起名 · stderr 审计行"]
    SERVE -->|"attach(地址, 尺寸, history)"| HC
    SHELL --> HC["src/hc/（L2）<br/>shell_args · attach(history)"]
    HC -->|"hc run --bg --no-parent --label crew.shell=1 -- 包装命令"| CORE["hc core"]
    HC -->|"terminal.attach{history}"| CORE
```

约束：请求体只有 `cwd`（`deny_unknown_fields`），没有程序、参数、环境和任务，所以不是上岗（DESIGN 第 3、12 条）；程序是服务端写死的包装命令（先 unset `CREW_*`，再 exec `$SHELL`）；起的终端只带 `crew.shell=1`、不带父终端；认网页 shell 看 label 加创建时的 argv；不写受管文件；没有 CLI 和 MCP 入口。

验证：PLAN §4.26 WB1、WB2 的验收；`git grep -nE 'run::launch|hc::run\(' -- src/serve/` 无输出。
