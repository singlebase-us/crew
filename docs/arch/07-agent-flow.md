# 协作图：数据从哪来

DESIGN 第 3、20 条，PLAN §4.16（第一期：`/api/flow/graph` + 页面）、§4.17（第二期：`/api/flow/activity`）。实线是第一期就有的，虚线是第二期新增的。

```mermaid
flowchart LR
    HC["hc core<br/>父子 · 状态 · label"] -->|"src/hc.rs：hc ls / hc get"| FLOW["src/flow.rs<br/>node_set · graph · activity<br/>label 缓存与偏移只在进程内存"]
    PROF["~/.crew 员工 profile<br/>头衔 · 配置的模型"] --> FLOW
    FILES["agent 会话文件（只读）<br/>~/.pi · ~/.claude · ~/.codex"] -.->|"按偏移增量读"| TR["src/agent/transcript/<br/>三种格式 → 事件"]
    TR -.-> FLOW
    FLOW --> G["/api/flow/graph"]
    FLOW -.-> A["/api/flow/activity"]
    G -->|"每 3 秒，页面可见时"| HOOK["useFlow.ts<br/>合并成 FlowGraph"]
    A -.->|"每 5 秒；404 时不画连线"| HOOK
    HOOK --> MODEL["model.ts · ported/shapes.ts<br/>归一 · 高亮路径 · 树/阶段布局"]
    MODEL --> VIEW["flow/view/*<br/>SVG 节点 · 连线 · 活动日志"]
```

约束：只读，不取正文（只取 `hc send` 的目标、`<hc from=…>` 的地址、工具名和短提示），不写缓存文件；`src/serve/` 只路由，会话格式只在 `src/agent/transcript/` 解析；挂在员工下、没有 crew label 的 agent 终端列为「非 crew 启动」。

验证：DESIGN 第 3、20 条验证表对应行；PLAN §4.16、§4.17 的「验收」。
