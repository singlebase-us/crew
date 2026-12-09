# ADR 0004：汇报关系记在 hc 标签上，通信沿汇报链

- 状态：已接受（2026-12-03，用户审过草案后拍板：删除 `profile.toml` 的 `reviews_to`、没有汇报标签不连线、并入 `crew.doing`、`crew msg` 以后再做；见 PLAN §4.33）
- 范围：`crew dispatch` / `revive` / `accept` / `brief`、新命令 `crew report-to`、系统提示（规程「Talking」一节与「你的汇报线」段）、`/api/flow/graph`；下一步的 `crew msg`
- 关联：DESIGN 第 22 条（入口与权限按角色分）、第 32 条（本决定）；PLAN §4.33
- 依据：`crew-rs-work/reports/2026-12-03-scout-agent-hierarchy.md` §1、§6；用户 2026-12-03 拍板（见 PLAN §4.33）

## 背景

员工不能派生 agent，所有终端都由 Commander 拉起，所以 hc 的 `parent`（启动关系）只有两层，画不出「初级 → 评审的高级 → Commander」。协作图和「完成后发给谁」原来都按启动关系或派活时写死在系统提示里的地址；revive 之后地址还会变。用户的问题是：「记下汇报对象的话，数据要怎么维护？hc 没有汇报对象功能，要给终端打标签吗？」

## 决定

1. **要打标签**：`crew.reports_to=<实例名>`、`crew.liaison=<实例名>,…` 写在被派活的终端上；不写 `~/.crew`。标签是运行期关系，终端结束就没了，不用另外清理。
2. **存实例名**：revive 换地址不换名字，`hc send` 收名字；目标是本项目的 Commander 时存 `^commander`，读时按项目现找当前的 Commander 终端（用户 2026-12-03：Commander 终端常常没有实例名）；别的没有名字的目标存 `@<地址>` 并警告。
3. **crew 写、crew 读**：`dispatch` 按 `--report-to` 写，没给就是派活人；`profile.toml` 的 `reviews_to` 删除（用户：汇报关系不该写死，交给 Commander）；`revive` 沿用；`report-to` 改并通知；`accept` 只清对接人，`crew.doing` 不摘（验收的人回来还要看它上一次在做什么，用户 2026-12-09）。读取时：标签指向的实例在岗 → 它；不在了 → Commander → 启动者；没有标签 → 不连线。
6. **`crew.doing`**：同样是终端标签，`dispatch` 从任务标题取默认值，Commander 用 `crew doing` 改，员工经 MCP `crew_doing` 只能改自己的。
4. **规程写通信规则**，crew 在「关于你」段写出汇报对象与对接人；规程字节上限从 1536 提到 2048。
5. **`crew msg` 是下一步**：校验 + 审计 + `hc send`，员工经 MCP 用。

## 不选的方案

- **写进 `~/.crew`（例如每个实例一个关系文件）**：要处理实例结束后的清理、revive 的迁移、并发写；而关系本来就只在终端活着时有意义，hc 标签天然跟着终端走。
- **存地址**：revive 之后全部失效（今天 t1xc → t1xq）。
- **档案里的 `reviews_to` 当默认汇报对象**：用户否决——汇报关系由 Commander 按任务定，不写死；同一个高级可能有多个实例，任务里还会临时改。
- **只改提示词、不记数据**：协作图、`brief`、`crew msg` 都需要机器可读的关系。

## 验证

PLAN §4.33.6 列的测试；协作图在测试替身里用带标签的假 hc 数据看连线：回退解析出的汇报边画普通实线，没有标签的旧实例不连线（用户 2026-12-03：虚线不要，旧数据不维护）。

## 后果

- 没有标签的旧实例不连线（左栏和 `crew brief` 照常列出），不补写、不维护；回退解析出的边与直指的边一样画实线。
- `hc send` 没有权限控制：规则在 `crew msg` 之前是软约束，之后是可审计的约束，仍不是安全边界。
