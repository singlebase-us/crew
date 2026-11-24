# 部署：crew 与数据、hc 在同一系统

DESIGN 第 14–16 条。外壳和浏览器可以在别处，`crew serve` 必须和它读写的 `~/.crew`、它调用的 hc 在同一个系统里；外壳从不经 `\\wsl.localhost` 读写数据。Linux / macOS 上外壳、`crew serve`、数据、hc 都在本机，等同下图的本机模式。

```mermaid
flowchart LR
    subgraph WIN["Windows"]
        APP["crew 桌面外壳<br/>WebView"]
        N["crew serve（原生，W1 之后）"]
        ND[("%USERPROFILE%\.crew<br/>hc.exe → agents")]
    end
    subgraph WSL["WSL2 发行版"]
        W["crew serve"]
        WD[("~/.crew（ext4）<br/>hc → agents")]
    end
    APP -->|"本机模式：直接启动"| N
    APP -->|"WSL 模式：wsl.exe -d 发行版 --cd 目录 --exec crew serve --port 0 --no-open --exit-on-stdin-close"| W
    APP -.->|"HTTP 127.0.0.1（WSL2 localhost 转发）"| W
    N --> ND
    W --> WD
```

原生和 WSL 是两份独立数据，外壳让用户选，不做同步。图中命令行是简写，完整 argv（crew 用绝对路径）以 PLAN §4.12 为准。

验证：`git grep -n '\.crew\|wsl.localhost\|wsl\$' -- desktop/` 无输出；D1 在 Windows 上两种模式各实际打开一次（截图）。
