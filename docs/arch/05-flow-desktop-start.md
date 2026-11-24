# 流程：桌面外壳启动与退出

DESIGN 第 15 条，PLAN §4.12（D1）。外壳只启动子进程、读地址、开窗口，不碰数据。

```mermaid
sequenceDiagram
    participant U as 用户
    participant A as 桌面外壳
    participant C as crew serve（子进程）
    participant V as WebView
    U->>A: 打开（首次：选本机或某个 WSL 发行版）
    A->>C: crew serve --port 0 --no-open --exit-on-stdin-close（stdin 管道，外壳持写端）
    C-->>A: stdout 第一行 http://127.0.0.1:#lt;port#gt;/?token=…
    A->>V: 打开该地址（服务端 302，换成 cookie）
    alt 子进程退出
        A-->>U: 窗口显示错误与提示
    else 用户关闭窗口
        A->>C: 结束子进程
    else 外壳被强杀
        A--)C: 系统关闭 stdin 写端，C 读到 EOF 后 exit 0
    end
```

验证：D1 的测试断言拉起子进程的完整 argv；关闭窗口后用 `pgrep -f 'crew serve'`（WSL 模式在发行版里执行）确认没有残留进程；强杀外壳（`taskkill /F`）后同样没有残留（PLAN §4.12「退出」）。
