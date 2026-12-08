# 协作图：数据从哪来

DESIGN 第 3、20 条，PLAN §4.16（`/api/flow/graph` + 页面）。图只画 hc 的父子关系与状态，不读 agent 的会话文件。

```mermaid
flowchart LR
    HC["hc core<br/>父子 · 状态 · label"] -->|"src/hc/：hc ls / hc get"| FLOW["src/flow/<br/>node_set · graph<br/>label 缓存只在进程内存"]
    PROF["~/.crew 员工 profile<br/>头衔 · 配置的模型"] --> FLOW
    FLOW --> G["/api/flow/graph"]
    G -->|"每 3 秒，页面可见时"| HOOK["useFlow.ts<br/>组成 FlowGraph"]
    HOOK --> MODEL["model.ts<br/>归一 · 高亮路径 · dagre 布局"]
    MODEL --> VIEW["flow/view/*<br/>React Flow 节点 · 连线"]
```

约束：只读、只看（不发消息、不读屏幕）；不写缓存文件，label 缓存只在 `crew serve` 进程内存里；`src/serve/` 只路由；挂在员工下、没有 crew label 的 agent 终端仍在接口的 `others` 字段里，前端从 2026-12-08 起不展示（用户去掉「其他终端」停靠栏）。

验证：DESIGN 第 3、20 条验证表对应行；PLAN §4.16 的「验收」。
