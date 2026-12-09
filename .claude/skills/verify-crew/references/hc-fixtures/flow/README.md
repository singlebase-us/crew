# 协作图夹具（假 hc）

`crew-verify launch --hc-fixture .claude/skills/verify-crew/references/hc-fixtures/flow` 用这一组：

- `ls.json`：`hc ls --json --label crew=1` 的回复（6 个 crew 实例）；
- `ls-all.json`：`hc ls --json --all` 的回复（再加根 `t12j`、普通终端 `t20a`、非 crew 启动的 claude `t21b`、已结束的 `t22c`）；
- `get/<地址>.json`：`hc get` 的回复，放 label（`crew.staff`、`crew.reports_to`：汇报对象写成 `@<地址>`，PLAN §4.33；协作图按它连线）和网页新开 shell 的 `argv`；
- `shells.json`：`hc ls --json --label crew.shell=1` 的回复（网页新开的 shell，PLAN §4.26 WK4）：一个 `t30s`（名字 `shell-1`、cwd `/tmp`（服务端要求起点目录真实存在，所以用 `/tmp` 这种哪台机器都有的目录））。它在 `get/t30s.json` 里的 `argv` 必须是服务端那条包装命令（`hc::shell_command`），否则 serve 不把它算进 `shells`、也不许 kill。

画出来应当是：

```
t12j commander（done）─┬─ t14m alice（working）─┬─ t15a bob（idle）
                       │                        └─ t16b carol（blocked，无 profile）
                       ├─ t17c dave（done，无 profile）── t18d erin（hc status = starting，画成 idle）
                       └─ t23e（没有终端名，label 是 bob）
```

- 高亮路径：`t12j → t14m`（alice 在 working）；`t12j` 自己是 done、下级在 working，节点显示「等待中」（`data-status="waiting"`，不显示时长，#296）；
- 其他终端（接口字段）：`others` 仍返回 `t21b`（`agent_not_crew`，排第一）、`t20a`（`terminal`）；`t22c` 已结束，不出现在里面。前端从 2026-12-08 起不展示「其他终端」（用户要求去掉停靠栏），这些行只用于校验 `/api/flow/graph` 的 `others` 字段。
- alice、bob 是 launch 种的基线员工，标题来自 profile；carol、dave、erin 没有 profile，标题为空。
- `t14m` 带 `cwd: /tmp`、`t16b` 带 `cwd: /home/p3g4s/crew-rs`（两个不同的起点目录：`ws-new-shell` 用前者断言 `--cwd`，分屏用后者断言「取被分那一格的目录，不是聚焦那格」）（WK4）：网页新开 shell 的起点目录取聚焦终端的 cwd，用 `/tmp` 这种哪台机器都有的目录，`hc.log` 里能看出 `--cwd /tmp` 不是项目根。
- `t23e` 模拟前台 `crew run`（PLAN §4.8）：hc 里没有终端名，只有 `get/t23e.json` 里的 `crew.staff: bob`，左栏和协作图应当显示 `lint 样例员工`（bob 的 title）而不是「（未命名）」。

左栏「Shell」一组也用 `shells.json`（WK4）：`t30s` 显示 `shell-1` 和 cwd，点开是 shell 格（关闭 = 结束它）。

改夹具时同步改这里的说明和 `references/features/{flow,workspace,terminal}.md` 的期望值。
