# 流程：桌面外壳启动与退出

DESIGN 第 15 条，PLAN §4.12（D1）。外壳只启动子进程、开窗口、搬运页面与 serve 之间的字节，不碰数据。

```mermaid
sequenceDiagram
    participant U as 用户
    participant A as 桌面外壳
    participant V as crew 窗口（app.html）
    participant C as crew serve --stdio（子进程）
    U->>A: 打开（首次：选择页选本机或某个 WSL 发行版；之后直接用上次的位置）
    A->>V: 立刻开窗口，首帧是主界面骨架屏（connecting）
    Note over A: 后台：WSL 预热 → 定 crew 路径（每个都先 serve --help 确认）
    A->>C: 拉起子进程（stdin / stdout 是帧通道，外壳持写端）
    C-->>A: CREW-STDIO/1 + hello（api 必须相等）
    A-->>V: backend-state → ready，页面挂真界面、拉数据
    alt 找不到 crew / 版本不符 / serve 退出且不再重启
        A-->>V: backend-state → failed：原因、「重试」「切换 WSL 环境…」
    else 托盘「退出」，或没有托盘时关闭窗口
        A->>C: 关 stdin、结束子进程
    else 外壳被强杀
        A--)C: 系统关闭 stdin 写端，C 读到 EOF 后 exit 0
    end
```

crew 路径的顺序见 PLAN §4.12「crew 路径」；一个都找不到时 crew 窗口的失败屏显示错误、怎么安装；点「切换 WSL 环境…」进选择页时「高级」已展开。关窗只隐藏（有托盘时）见下。

关窗缩到托盘的判断是 `desktop/src/tray.rs` 的 `on_close`、`reopen`（PLAN §4.12「关窗缩到托盘」）。

验证：D1 的测试断言拉起子进程的完整 argv；托盘「退出」（没有托盘时关闭窗口）后用 `pgrep -f 'crew serve'`（WSL 模式在发行版里执行）确认没有残留进程；强杀外壳（`taskkill /F`）后同样没有残留（PLAN §4.12「退出」）。
