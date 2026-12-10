# 改动视图：数据从哪来

DESIGN 第 38 条（修改稿在 ADR 0011 附录 A），ADR 0011（已接受），PLAN §4.40。只读：crew 不写索引、不拿 git 的锁。**还没实现**（CH1–CH4）。实例范围：左栏里的全部实例，每个按自己的 `crew.project` 核对。

```mermaid
flowchart LR
    HC["hc core<br/>crew=1 的实例 · label · cwd"] -->|"src/hc/：hc ls / hc get"| T["changes::target<br/>哪些算实例、用哪个目录"]
    T --> GIT["changes::git<br/>唯一起 git 的地方，7 个只读子命令<br/>GIT_OPTIONAL_LOCKS=0"]
    GIT -->|"status · diff · log · show · cat-file"| WT["实例的 worktree<br/>（只读）"]
    GIT --> P["changes::parse / image<br/>纯函数 · 上限 · 截断"]
    P --> API["/api/changes*<br/>serve 读线程池，最多占 2 个<br/>每个请求一个截止时间"]
    API -->|"摘要、详情每 10 秒；历史在 HEAD 变时；<br/>diff / 图片展开时；页面限流 2 个"| UI["web/src/changes/*<br/>徽标 · 右栏 · 整页"]
```

约束：

- `src/serve/` 只做路由切分、百分号解码和并发名额（最多 2 个，多的 503）；
- 带期限的子进程在 `infra/proc.rs`，`Command::new` 只写在 `changes/git.rs`（`SPAWN_ALLOWED`），子命令只能是 `Sub` 枚举里的 7 个；
- 一个请求一个截止时间（摘要 4 秒、其余 8 秒），hc 与 git 调用都受它约束；
- 不比较分支，没有基线。

验证：PLAN §4.40.7。
