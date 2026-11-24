# 部署：crew 与数据、hc 在同一系统

DESIGN 第 14–16 条。外壳和浏览器可以在别处，`crew serve` 必须和它读写的 `~/.crew`、它调用的 hc 在同一个系统里；外壳从不经 `\\wsl.localhost` 读写数据。Linux / macOS 上外壳、`crew serve`、数据、hc 都在本机，等同下图的本机模式。

```mermaid
flowchart LR
    subgraph WIN["Windows"]
        APP["crew 桌面外壳<br/>WebView"]
        N["自带的 crew.exe serve<br/>（安装目录，和外壳同目录）"]
        ND[("%USERPROFILE%\.crew<br/>hc.exe → agents")]
    end
    subgraph WSL["WSL2 发行版"]
        W["crew serve<br/>（自动探测到的 crew-rs）"]
        WD[("~/.crew（ext4）<br/>hc → agents")]
    end
    APP -->|"本机模式：直接启动"| N
    APP -->|"WSL 模式：wsl.exe -d 发行版 --cd 目录 --exec crew serve --port 0 --no-open --exit-on-stdin-close"| W
    APP -.->|"HTTP 127.0.0.1（WSL2 localhost 转发）"| W
    N --> ND
    W --> WD
```

原生和 WSL 是两份独立数据，外壳让用户选，不做同步。图中命令行是简写，完整 argv（crew 用绝对路径）以 PLAN §4.12 为准。

安装包（NSIS，按用户安装）把 `crew-desktop.exe`、同版本的 `crew.exe`、`WebView2Loader.dll` 装进 `%LOCALAPPDATA%\Programs\crew\`，本机模式直接用旁边的 `crew.exe`。WSL 里的 crew-rs 由用户自己装在发行版里，外壳用登录 shell 的 `command -v crew` 和常见目录探测，`serve --help` 不含 `--no-open` 的（Python 版）一律排除。

验证：安装后安装目录里有上述文件、本机模式不填路径即可启动；`git grep -n '\.crew\|wsl.localhost\|wsl\$' -- desktop/` 无输出；D1 在 Windows 上两种模式各实际打开一次（截图）。
